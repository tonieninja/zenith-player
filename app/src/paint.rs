// Napisy rysowane w Ruście przez ukryte okno Slinta (LyricTile): szyna tekstu na warstwach i zwykły tekst z kaną.
use crate::ui::LyricTile;
use i_slint_core::textlayout::sharedparley::{zenith_probe_arm, zenith_probe_take, ZenithProbe};
use slint::ComponentHandle;

/// Naturalna wysokość wiersza Outfit (typo 1000+260), od której Slint liczy line-height-factor.
pub const OUTFIT_LH: f32 = 1.26;

/// Piksele ARGB z kolorami przemnożonymi przez alfę.
pub struct Tile {
    pub px: Vec<u32>,
    pub w: i32,
    pub h: i32,
}

impl Tile {
    /// Wycinek [x0, y0, x1, y1] w granicach kafelka.
    pub fn crop(&self, [x0, y0, x1, y1]: [f32; 4]) -> Tile {
        let at = |v: f32, max: i32| (v as i32).clamp(0, max);
        let (x0, x1, y0, y1) = (at(x0, self.w), at(x1, self.w), at(y0, self.h), at(y1, self.h));
        let line = |y: i32| &self.px[(y * self.w + x0) as usize..(y * self.w + x1) as usize];
        Tile { px: (y0..y1).flat_map(line).copied().collect(), w: x1 - x0, h: y1 - y0 }
    }
}

/// Kafelek `src` nałożony na `dst` w (x, y).
pub fn over(dst: &mut Tile, src: &Tile, x: i32, y: i32) {
    for row in 0..src.h {
        let dy = y + row;
        if dy < 0 || dy >= dst.h {
            continue;
        }
        for col in 0..src.w {
            let dx = x + col;
            let s = src.px[(row * src.w + col) as usize];
            if dx < 0 || dx >= dst.w || s >> 24 == 0 {
                continue;
            }
            let d = &mut dst.px[(dy * dst.w + dx) as usize];
            let keep = 255 - (s >> 24);
            let ch = |sh: u32| ((s >> sh & 255) + ((*d >> sh & 255) * keep + 127) / 255).min(255);
            *d = ch(24) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
        }
    }
}

/// Części jedna pod drugą w kafelku `w`×`h`; pominięte zostają przezroczyste.
pub fn compose(parts: &[(&Tile, i32)], w: i32, h: i32) -> Tile {
    let mut px = vec![0u32; (w * h).max(1) as usize];
    for (t, y) in parts {
        let cols = t.w.min(w) as usize;
        for row in 0..t.h.min(h - y) {
            let src = (row * t.w) as usize;
            let at = ((y + row) * w) as usize;
            px[at..at + cols].copy_from_slice(&t.px[src..src + cols]);
        }
    }
    Tile { px, w, h }
}

/// Obraz Slinta z kafelka (zwykły tekst z kaną w liście).
pub fn image(t: &Tile) -> slint::Image {
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(t.w as u32, t.h as u32);
    for (dst, p) in buf.make_mut_slice().iter_mut().zip(&t.px) {
        let c = |sh: u32| (p >> sh & 255) as u8;
        *dst = slint::Rgba8Pixel::new(c(16), c(8), c(0), c(24));
    }
    slint::Image::from_rgba8_premultiplied(buf)
}

pub struct Painter {
    pub tile: LyricTile,
}

impl Painter {
    pub fn new(scale: f32) -> Result<Self, String> {
        let tile = i_slint_backend_winit::offscreen(LyricTile::new).map_err(|e| e.to_string())?;
        tile.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        Ok(Painter { tile })
    }

    /// Zrzut napisu o rozmiarze w px logicznych.
    pub fn snapshot(&self, w: f32, h: f32) -> Tile {
        self.tile.window().set_size(slint::LogicalSize::new(w, h));
        let Ok(shot) = self.tile.window().take_snapshot() else {
            return Tile {
                px: vec![0],
                w: 1,
                h: 1,
            };
        };
        let px = shot
            .as_slice()
            .iter()
            .map(|p| {
                let a = u32::from(p.a);
                let pm = |c: u8| (u32::from(c) * a + 127) / 255;
                a << 24 | pm(p.r) << 16 | pm(p.g) << 8 | pm(p.b)
            })
            .collect();
        Tile {
            px,
            w: shot.width() as i32,
            h: shot.height() as i32,
        }
    }

    /// Czytanie nad kanji (rt: 0,5 em, 600, bez odstępów liter) w kolorze tekstu pod nim.
    fn kana(&self, text: &str, em: f32, ink: slint::Color) -> Tile {
        let t = &self.tile;
        t.set_text(text.into());
        t.set_font_size(em * 0.5);
        t.set_weight(600);
        t.set_tracking(0.0);
        t.set_italic(false);
        t.set_right(false);
        t.set_lhf(1.0);
        t.set_ink(ink);
        let w = t.get_text_width().ceil();
        t.set_wrap_width(w);
        self.snapshot(w, t.get_text_height())
    }

    /// Kana tuż nad literami wiersza `base` (CSS line-height `css_lh`); nad pierwszym wychodzi ponad tekst,
    /// stąd zapas u góry (ostatnia wartość, px), o który przesunięta jest też geometria bajtów `words`.
    pub fn ruby(
        &self,
        ruby: &[(String, Option<String>)],
        words: Vec<usize>,
        em: f32,
        ink: slint::Color,
        css_lh: f32,
        base: impl FnOnce() -> Tile,
    ) -> (Tile, ZenithProbe, i32) {
        let n = words.len();
        let mut offsets = words;
        let mut readings = Vec::new();
        let mut at = 0;
        for (text, reading) in ruby {
            if let Some(r) = reading {
                offsets.extend([at, at + text.len()]);
                readings.push(r.as_str());
            }
            at += text.len();
        }
        zenith_probe_arm(offsets);
        let base = base();
        let mut probe = zenith_probe_take().unwrap_or_default();
        let mut kana = Vec::with_capacity(readings.len());
        for (k, reading) in readings.iter().enumerate() {
            let carets = (probe.carets.get(n + 2 * k), probe.carets.get(n + 2 * k + 1));
            let (Some(&(ls, xs)), Some(&(le, xe))) = carets else {
                continue;
            };
            let Some(line) = probe.lines.get(le) else {
                continue;
            };
            // początek kawałka na złamaniu wiersza ma kursor na końcu poprzedniego
            let x0 = if ls == le { xs } else { line[0] };
            let t = self.kana(reading, em, ink);
            let lh = line[3] - line[2];
            let glyphs_top = line[2] + lh * (1.0 - OUTFIT_LH / css_lh) / 2.0;
            let x = ((x0 + xe - t.w as f32) / 2.0).round() as i32;
            let y = (glyphs_top - t.h as f32).round() as i32;
            kana.push((x.clamp(0, (base.w - t.w).max(0)), y, t));
        }
        let pad = kana.iter().map(|k| -k.1).max().unwrap_or(0).max(0);
        let mut out = compose(&[(&base, pad)], base.w, base.h + pad);
        for (x, y, t) in &kana {
            over(&mut out, t, *x, y + pad);
        }
        probe.carets.truncate(n);
        for l in &mut probe.lines {
            l[2] += pad as f32;
            l[3] += pad as f32;
        }
        (out, probe, pad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kana_lands_over_the_base() {
        let px = |a: u32| a << 24 | 0x00ff_ffff;
        let mut base = compose(&[], 3, 2);
        over(
            &mut base,
            &Tile {
                px: vec![px(255); 2],
                w: 1,
                h: 2,
            },
            1,
            -1,
        );
        assert_eq!(base.px, vec![0, px(255), 0, 0, 0, 0]);
        // półprzezroczyste na pełnym zostaje pełne
        let mut full = Tile {
            px: vec![px(255)],
            w: 1,
            h: 1,
        };
        over(
            &mut full,
            &Tile {
                px: vec![128 << 24 | 0x0080_8080],
                w: 1,
                h: 1,
            },
            0,
            0,
        );
        assert_eq!(full.px[0] >> 24, 255);
    }
}
