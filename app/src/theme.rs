// Kolory motywu liczone tak jak w src/theme.css: oklch(from …) i color-mix(in srgb …) przeglądarki.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl Rgba {
    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn to_slint(self) -> slint::Color {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        slint::Color::from_argb_u8(c(self.a), c(self.r), c(self.g), c(self.b))
    }
}

/// color-mix(in srgb, a p, b): mieszanie na wartościach premultiplied, jak w CSS Color 5.
pub fn mix(a: Rgba, p: f32, b: Rgba) -> Rgba {
    let q = 1.0 - p;
    let alpha = a.a * p + b.a * q;
    if alpha == 0.0 {
        return Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
    }
    let ch = |x: f32, y: f32| (x * a.a * p + y * b.a * q) / alpha;
    Rgba {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
        a: alpha,
    }
}

/// Tło okna z .glass-static-backdrop i .glass-overlay-dark (base.css) na kolorze okna Tauri, w pięciu
/// punktach od góry; jeden nieprzezroczysty gradient nie gubi poziomów na zaokrągleniach dwóch warstw alfa.
pub fn backdrop(t: &Tokens, glass: [f32; 2], over: [f32; 2]) -> [Rgba; 5] {
    let window = if t.dark { rgb(0x171a22) } else { rgb(0xf6f7fb) };
    [0.0, 0.25, 0.5, 0.75, 1.0].map(|y: f32| {
        // gradient CSS interpoluje na wartościach premultiplied
        let a = glass[0] + (glass[1] - glass[0]) * y;
        let pre = |top: f32, bottom: f32| top * glass[0] * (1.0 - y) + bottom * glass[1] * y;
        let glass = |top: f32, bottom: f32, under: f32| pre(top, bottom) + under * (1.0 - a);
        let o = over[0] + (over[1] - over[0]) * y;
        let ch = |top: f32, bottom: f32, under: f32, low: f32| {
            glass(top, bottom, under) * (1.0 - o) + low * o
        };
        Rgba {
            r: ch(t.bg.r, t.bg_low.r, window.r, t.bg_low.r),
            g: ch(t.bg.g, t.bg_low.g, window.g, t.bg_low.g),
            b: ch(t.bg.b, t.bg_low.b, window.b, t.bg_low.b),
            a: 1.0,
        }
    })
}

/// Tło okna z materiałem Windows za sobą (glass.css): sama nakładka --bg z kryciem --glass-fill; z okładką
/// zostaje pod nią .glass-static-backdrop.has-track (--bg 0,94 → --bg-low 0,98), więc tło jest półprzezroczyste.
pub fn glass_backdrop(t: &Tokens, fill: f32, cover: bool) -> [Rgba; 5] {
    let top = t.bg.alpha(fill);
    [0.0, 0.25, 0.5, 0.75, 1.0].map(|y: f32| {
        if !cover {
            return top;
        }
        let a = 0.94 + 0.04 * y;
        // gradient CSS na wartościach premultiplied, potem nakładka source-over
        let under = |c0: f32, c1: f32| (c0 * 0.94 * (1.0 - y) + c1 * 0.98 * y) * (1.0 - fill);
        let out = fill + a * (1.0 - fill);
        let ch = |c: f32, c0: f32, c1: f32| (c * fill + under(c0, c1)) / out;
        Rgba {
            r: ch(t.bg.r, t.bg.r, t.bg_low.r),
            g: ch(t.bg.g, t.bg.g, t.bg_low.g),
            b: ch(t.bg.b, t.bg.b, t.bg_low.b),
            a: out,
        }
    })
}

fn lin(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn gam(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB → (L, a, b) w OKLab.
pub fn oklab(c: Rgba) -> (f32, f32, f32) {
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

pub fn from_oklab(l: f32, a: f32, b: f32, alpha: f32) -> Rgba {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    // poza gamutem przeglądarka przycina kanały, więc robimy to samo
    let ch = |v: f32| gam(v.clamp(0.0, 1.0));
    Rgba {
        r: ch(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: ch(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_),
        b: ch(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: alpha,
    }
}

/// oklch(from c clamp(lo, l, hi) c h): jasność przycięta, odcień i nasycenie bez zmian.
pub fn clamp_l(c: Rgba, lo: f32, hi: f32) -> Rgba {
    let (l, a, b) = oklab(c);
    from_oklab(l.clamp(lo, hi), a, b, c.a)
}

/// Tło pod biały napis: luminancja Y najwyżej 0,18 przez skalowanie w XYZ (theme.css, --fill-k).
pub fn dim_for_white(c: Rgba) -> Rgba {
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let y = 0.212_639 * r + 0.715_169 * g + 0.072_192 * b;
    let k = if y > 0.18 { 0.18 / y } else { 1.0 };
    Rgba {
        r: gam(r * k),
        g: gam(g * k),
        b: gam(b * k),
        a: c.a,
    }
}

#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub ink: Rgba,
    pub shade: f32,
    pub lift: f32,
    pub bg: Rgba,
    pub bg_low: Rgba,
    pub bar: Rgba,
    pub raised: Rgba,
    pub raised_2: Rgba,
    pub text_strong: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub danger: Rgba,
    pub ok: Rgba,
    pub warn: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
    /// --accent-base przed dopasowaniem jasności do motywu (karta udostępniania jest zawsze ciemna)
    pub accent_base: Rgba,
    pub accent_1: Rgba,
    pub accent_2: Rgba,
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
}

impl Tokens {
    /// Motyw ciemny z theme.css; `accent` i `accent2` to kolor z okładki albo użytkownika, inaczej domyślne.
    pub fn dark(accent: Option<(Rgba, Rgba)>) -> Self {
        let (a1, a2) = accent.unwrap_or((rgb(0x7eb4ff), rgb(0x4d8cff)));
        let t = rgb(0xf4f6ff);
        Self {
            dark: true,
            ink: rgb(0xffffff),
            shade: 1.0,
            lift: 1.0,
            bg: rgb(0x0a0b10),
            bg_low: rgb(0x06070b),
            bar: rgb(0x101219),
            raised: rgb(0x1b1d26),
            raised_2: rgb(0x23252f),
            text_strong: rgb(0xffffff),
            text_primary: t,
            text_secondary: t.alpha(0.82),
            text_muted: t.alpha(0.55),
            danger: rgb(0xff8f8a),
            ok: rgb(0x7ce8a0),
            warn: rgb(0xf5c96a),
            primary: clamp_l(rgb(0xffffff), 0.66, 1.0),
            on_primary: rgb(0x07070b),
            accent_base: a1,
            accent_1: clamp_l(a1, 0.66, 1.0),
            accent_2: clamp_l(a2, 0.66, 1.0),
            accent_fill: dim_for_white(a2),
            on_accent: rgb(0x0a0c12),
        }
    }

    /// Motyw jasny z theme.css (:root[data-theme='light']).
    pub fn light(accent: Option<(Rgba, Rgba)>) -> Self {
        let (a1, a2) = accent.unwrap_or((rgb(0x1d5fd1), rgb(0x4d8cff)));
        let ink = rgb(0x101422);
        Self {
            dark: false,
            ink,
            shade: 0.2,
            lift: 20.0,
            bg: rgb(0xf6f7fb),
            bg_low: rgb(0xebeef6),
            bar: rgb(0xfbfcfe),
            raised: rgb(0xffffff),
            raised_2: rgb(0xffffff),
            text_strong: rgb(0x0b0e18),
            text_primary: rgb(0x141827),
            text_secondary: ink.alpha(0.84),
            text_muted: ink.alpha(0.68),
            danger: rgb(0xb3261e),
            ok: rgb(0x11703a),
            warn: rgb(0x7a5200),
            primary: clamp_l(rgb(0x161a29), 0.0, 0.5),
            on_primary: rgb(0xffffff),
            accent_base: a1,
            accent_1: clamp_l(a1, 0.0, 0.5),
            accent_2: clamp_l(a2, 0.0, 0.5),
            accent_fill: dim_for_white(a2),
            on_accent: rgb(0xffffff),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn backdrop_composes_like_css() {
        let t = Tokens::dark(None);
        let [top, _, _, _, bottom] = backdrop(&t, [0.94, 0.98], [0.4, 0.85]);
        // góra: 10·0,94 + 23·0,06 na oknie, potem 40% bg-low; dół: 6·0,98 + 23·0,02, potem 85%
        assert!((top.r * 255.0 - 8.87).abs() < 0.05);
        assert!((bottom.r * 255.0 - 6.05).abs() < 0.05);
    }

    use super::*;

    #[test]
    fn glass_backdrop_lets_the_material_through() {
        let t = Tokens::dark(None);
        let plain = glass_backdrop(&t, 0.45, false);
        assert!(plain
            .iter()
            .all(|c| (c.a - 0.45).abs() < 1e-6 && *c == t.bg.alpha(0.45)));
        // z okładką: 0,45 + 0,94 · 0,55 u góry, kolor to wciąż --bg
        let [top, .., bottom] = glass_backdrop(&t, 0.45, true);
        assert!((top.a - 0.967).abs() < 1e-3 && (bottom.a - 0.989).abs() < 1e-3);
        assert_eq!(hex(top), hex(t.bg));
    }

    fn hex(c: Rgba) -> u32 {
        let c = c.to_slint();
        (c.red() as u32) << 16 | (c.green() as u32) << 8 | c.blue() as u32
    }

    #[test]
    fn oklab_round_trips_and_matches_known_values() {
        let (l, a, b) = oklab(rgb(0xffffff));
        assert!((l - 1.0).abs() < 1e-3 && a.abs() < 1e-3 && b.abs() < 1e-3);
        // czerwień z przykładów specyfikacji OKLab: L 0,628
        assert!((oklab(rgb(0xff0000)).0 - 0.628).abs() < 1e-3);
        for c in [0x7eb4ff, 0x4d8cff, 0x123456, 0xe0c040] {
            let (l, a, b) = oklab(rgb(c));
            assert_eq!(hex(from_oklab(l, a, b, 1.0)), c);
        }
    }

    #[test]
    fn accent_is_lifted_only_when_too_dark() {
        // domyślny akcent ma L ≈ 0,77, więc zostaje; ciemny granat idzie w górę do 0,66
        assert_eq!(hex(clamp_l(rgb(0x7eb4ff), 0.66, 1.0)), 0x7eb4ff);
        assert!((oklab(clamp_l(rgb(0x1d2a6e), 0.66, 1.0)).0 - 0.66).abs() < 2e-3);
    }

    #[test]
    fn color_mix_follows_css_premultiplied_rule() {
        // color-mix(in srgb, #4d8cff 12%, transparent): kolor bez zmian, krycie 0,12
        let m = mix(rgb(0x4d8cff), 0.12, rgb(0).alpha(0.0));
        assert_eq!(hex(m), 0x4d8cff);
        assert!((m.a - 0.12).abs() < 1e-6);
        assert_eq!(hex(mix(rgb(0xffffff), 0.5, rgb(0))), 0x808080);
    }

    #[test]
    fn fill_under_white_text_stays_dark_enough() {
        let f = dim_for_white(rgb(0x7eb4ff));
        let y = |c: Rgba| 0.212_639 * lin(c.r) + 0.715_169 * lin(c.g) + 0.072_192 * lin(c.b);
        assert!(y(f) <= 0.1801);
        assert_eq!(hex(dim_for_white(rgb(0x202020))), 0x202020);
    }
}
