use crate::appearance::theme::{rgb, Rgba, Tokens};
use zenith_player_lib::{self as zp, prefs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Zenith,
    Coral,
    Fjord,
    Pixel,
    Contrast,
    Mono,
    Gazette,
    Brut,
    Glass,
    Hifi,
    Mochi,
    Blueprint,
}

pub fn read() -> Skin {
    of(prefs::value("zenith_skin").as_deref())
}

pub fn of(id: Option<&str>) -> Skin {
    match id {
        Some("coral") => Skin::Coral,
        Some("fjord") => Skin::Fjord,
        Some("pixel") => Skin::Pixel,
        Some("contrast") => Skin::Contrast,
        Some("mono") => Skin::Mono,
        Some("gazette") => Skin::Gazette,
        Some("brut") => Skin::Brut,
        Some("glass") => Skin::Glass,
        Some("hifi") => Skin::Hifi,
        Some("mochi") => Skin::Mochi,
        Some("blueprint") => Skin::Blueprint,
        _ => Skin::Zenith,
    }
}

const fn grey(v: u32, a: f32) -> Rgba {
    rgb(v * 0x010101).alpha(a)
}

impl Skin {
    pub fn look(self) -> &'static str {
        match self {
            Skin::Mono => "mono",
            Skin::Gazette => "gazette",
            Skin::Brut => "brut",
            Skin::Glass => "glass",
            Skin::Hifi => "hifi",
            Skin::Mochi => "mochi",
            Skin::Blueprint => "blueprint",
            _ => "",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Skin::Zenith => "",
            Skin::Coral => "coral",
            Skin::Fjord => "fjord",
            Skin::Pixel => "pixel",
            _ => "contrast",
        }
    }

    pub fn colors(self, light: bool) -> Option<(Rgba, Rgba, Rgba)> {
        let hex = |p: u32, a: u32, b: u32| Some((rgb(p), rgb(a), rgb(b)));
        match (self, light) {
            (Skin::Zenith, _) => None,
            (Skin::Coral, false) => hex(0xffffff, 0xff4e6b, 0xfa2d48),
            (Skin::Coral, true) => hex(0x1d1d1f, 0xd70026, 0xfa2d48),
            (Skin::Fjord, false) => hex(0xffffff, 0x60cdff, 0x4cc2ff),
            (Skin::Fjord, true) => hex(0x1b1b1b, 0x005fb8, 0x005fb8),
            (Skin::Pixel, false) => hex(0xffffff, 0x8fb8ff, 0x2f6fd0),
            (Skin::Pixel, true) => hex(0x000000, 0x000080, 0x000080),
            (Skin::Contrast, false) => hex(0xffffff, 0xffffff, 0xffffff),
            (Skin::Contrast, true) => hex(0x000000, 0x000000, 0x000000),
            (Skin::Mono, false) => hex(0xb8f5b0, 0x7ee787, 0x56d364),
            (Skin::Mono, true) => hex(0x14532d, 0x166534, 0x166534),
            (Skin::Gazette, false) => hex(0xefe6d4, 0xff9d85, 0xe5674a),
            (Skin::Gazette, true) => hex(0x1a1714, 0xa3211c, 0xa3211c),
            (Skin::Brut, false) => hex(0xffd84d, 0xff8fc7, 0xff5fae),
            (Skin::Brut, true) => hex(0x2b2be0, 0xc2185b, 0xc2185b),
            (Skin::Glass, false) => hex(0xffffff, 0xffffff, 0xffffff),
            (Skin::Glass, true) => hex(0x0a0d13, 0x0a0d13, 0x0a0d13),
            (Skin::Hifi, false) => hex(0xefe6d2, 0xffb347, 0xff8a1f),
            (Skin::Hifi, true) => hex(0x1d1a16, 0x9c3a00, 0x9c3a00),
            (Skin::Mochi, false) => hex(0xf6b3c0, 0xf6b3c0, 0xa9bd6b),
            (Skin::Mochi, true) => hex(0x7a2433, 0xb33a50, 0xb3485a),
            (Skin::Blueprint, false) => hex(0xffffff, 0xffd23f, 0x9cc7ff),
            (Skin::Blueprint, true) => hex(0x12305f, 0xc93a17, 0xc93a17),
        }
    }

    pub fn font(self) -> Option<&'static str> {
        match self {
            Skin::Coral | Skin::Fjord => Some("Segoe UI Variable Text"),
            Skin::Pixel => Some(PIXEL_FONT),
            Skin::Mono => Some(if cfg!(windows) { "Consolas" } else { "DejaVu Sans Mono" }),
            Skin::Gazette => Some(if cfg!(windows) { "Georgia" } else { "DejaVu Serif" }),
            Skin::Brut | Skin::Blueprint if cfg!(windows) => Some("Bahnschrift"),
            Skin::Mochi => Some(NUNITO),
            _ => None,
        }
    }

    pub fn head_font(self) -> Option<&'static str> {
        match self {
            Skin::Hifi => Some("Michroma"),
            Skin::Mochi => Some(NUNITO),
            Skin::Blueprint => Some(STENCIL),
            _ => None,
        }
    }

    pub fn sung_font(self) -> Option<&'static str> {
        self.head_font().filter(|_| self != Skin::Hifi)
    }

    pub fn load_fonts(self) {
        use slint::fontique_012::fontique::{Blob, FontInfoOverride};
        thread_local!(static DONE: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) });
        let Some(name) = self.head_font().filter(|n| !DONE.with_borrow(|d| d.contains(n))) else { return };
        let data: &'static [u8] = match self {
            Skin::Hifi => include_bytes!("../../ui/fonts/Michroma.ttf"),
            Skin::Mochi => include_bytes!("../../ui/fonts/Nunito.ttf"),
            _ => include_bytes!("../../ui/fonts/ZenithStencil.ttf"),
        };
        let info = FontInfoOverride { family_name: Some(name), ..Default::default() };
        slint::fontique_012::shared_collection().register_fonts(Blob::new(std::sync::Arc::new(data)), Some(info));
        DONE.with_borrow_mut(|d| d.push(name));
    }

    pub fn surfaces(self, t: &mut Tokens) {
        let light = !t.dark;
        let own = match (self, light) {
            (Skin::Mono, false) => Some(([0x0b0f0c, 0x0b0f0c, 0x141b16, 0x1c251f], 0xd5e8d4, [0.8, 0.62])),
            (Skin::Mono, true) => Some(([0xf4f7f1, 0xf4f7f1, 0xffffff, 0xe4ebdf], 0x12261a, [0.82, 0.68])),
            (Skin::Gazette, false) => Some(([0x1b1916, 0x1b1916, 0x262320, 0x302c28], 0xf2ebdf, [0.8, 0.62])),
            (Skin::Gazette, true) => Some(([0xfbf7ee, 0xfbf7ee, 0xfffdf8, 0xf1eadb], 0x1c1813, [0.82, 0.68])),
            (Skin::Brut, false) => Some(([0x15121d, 0x33245e, 0x241f33, 0x3a3252], 0xffffff, [0.84, 0.68])),
            (Skin::Brut, true) => Some(([0xfff8e7, 0xffd95c, 0xffffff, 0xffe9a3], 0x111111, [0.86, 0.72])),
            (Skin::Glass, false) => Some(([0x0d0f14, 0x12141a, 0x1c1f27, 0x2a2e38], 0xffffff, [0.86, 0.7])),
            (Skin::Glass, true) => Some(([0xe9eef5, 0xf3f6fa, 0xffffff, 0xdfe6ef], 0x0a0d13, [0.86, 0.74])),
            (Skin::Hifi, false) => Some(([0x24211d, 0x2c2925, 0x35322c, 0x47423b], 0xefe6d2, [0.84, 0.7])),
            (Skin::Hifi, true) => Some(([0xd5cdbd, 0xdfd8c9, 0xece6d9, 0xf7f3ea], 0x1d1a16, [0.86, 0.76])),
            (Skin::Mochi, false) => Some(([0x33181d, 0x472329, 0x472329, 0x5a2f35], 0xfbeede, [0.84, 0.7])),
            (Skin::Mochi, true) => Some(([0xf6e9d3, 0xfffaf0, 0xfffaf0, 0xffffff], 0x40191f, [0.86, 0.76])),
            (Skin::Blueprint, false) => Some(([0x123f86, 0x103a7c, 0x174a9a, 0x1f58b0], 0xf0f6ff, [0.86, 0.74])),
            (Skin::Blueprint, true) => Some(([0xf3f0e6, 0xece8da, 0xfaf8f1, 0xe2ddcb], 0x12305f, [0.88, 0.76])),
            _ => None,
        };
        if let Some(([bg, bar, raised, raised_2], ink, [soft, muted])) = own {
            [t.bg, t.bg_low, t.bar, t.raised, t.raised_2] = [bg, bg, bar, raised, raised_2].map(rgb);
            [t.text_primary, t.text_secondary, t.text_muted] = [1.0, soft, muted].map(|a| rgb(ink).alpha(a));
            if light && matches!(self, Skin::Mochi | Skin::Blueprint) {
                t.text_strong = rgb(ink);
            }
            t.shade = 0.0;
            return;
        }
        let (s, text) = match (self, light) {
            (Skin::Coral, false) => (
                [30, 30, 40, 46, 56],
                [grey(255, 0.92), grey(255, 0.64), grey(255, 0.56)],
            ),
            (Skin::Coral, true) => (
                [255, 255, 246, 255, 255],
                [grey(0, 0.88), grey(0, 0.6), grey(0, 0.58)],
            ),
            (Skin::Fjord, false) => (
                [39, 32, 32, 44, 50],
                [grey(255, 1.0), grey(255, 0.79), grey(255, 0.58)],
            ),
            (Skin::Fjord, true) => (
                [249, 243, 243, 252, 255],
                [grey(0x1b, 1.0), grey(0, 0.67), grey(0, 0.6)],
            ),
            (Skin::Pixel, false) => (
                [24, 56, 56, 56, 56],
                [grey(0xf0, 1.0), grey(0xdc, 1.0), grey(0xb4, 1.0)],
            ),
            (Skin::Pixel, true) => (
                [255, 192, 192, 192, 192],
                [grey(0, 1.0), grey(0x1c, 1.0), grey(0x40, 1.0)],
            ),
            (Skin::Contrast, false) => (
                [0, 0, 0, 12, 22],
                [grey(255, 1.0), grey(255, 0.88), grey(255, 0.74)],
            ),
            (Skin::Contrast, true) => ([255; 5], [grey(0, 1.0), grey(0, 0.88), grey(0, 0.74)]),
            _ => return,
        };
        let mut s = s.map(|v| grey(v, 1.0));
        if self == Skin::Coral {
            let b = |c: Rgba| Rgba {
                b: c.b + 2.0 / 255.0,
                ..c
            };
            s[2] = b(s[2]);
            if !light {
                s[3] = b(s[3]);
                s[4] = b(s[4]);
            }
        }
        [t.bg, t.bg_low, t.bar, t.raised, t.raised_2] = s;
        [t.text_primary, t.text_secondary, t.text_muted] = text;
        if self == Skin::Pixel {
            t.shade = 0.0;
        }
    }

    pub fn backdrop(self, t: &Tokens) -> Option<[Rgba; 5]> {
        match self {
            Skin::Zenith => None,
            Skin::Fjord => Some([t.bar; 5]),
            Skin::Pixel => Some([t.bar; 5]),
            _ => Some([t.bg; 5]),
        }
    }
}

const NUNITO: &str = "Nunito";
const STENCIL: &str = "Zenith Stencil";

#[cfg(windows)]
pub fn han_fallback(lang: &str) {
    use slint::fontique_012::fontique::{FallbackKey, GenericFamily, Script};
    thread_local!(static DONE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    let was = DONE.replace(lang.to_string());
    if was == lang {
        return;
    }
    let all = ["Microsoft YaHei UI", "Microsoft JhengHei UI", "Yu Gothic UI", "Malgun Gothic"];
    let first = match lang {
        "zh-CN" => 0,
        "zh-TW" => 1,
        "ko" => 3,
        _ => 2,
    };
    let mut c = slint::fontique_012::shared_collection();
    let rest = all.iter().enumerate().filter(|(i, _)| *i != first).map(|(_, n)| *n);
    let ids: Vec<_> = std::iter::once(all[first]).chain(rest).filter_map(|n| c.family_id(n)).collect();
    if !ids.is_empty() {
        c.set_fallbacks(FallbackKey::new(Script::from_bytes(*b"Hani"), None), ids.into_iter());
    }
    if let Some(id) = c.family_id("Segoe UI Symbol").filter(|_| was.is_empty()) {
        c.append_generic_families(GenericFamily::SansSerif, std::iter::once(id));
    }
}

#[cfg(not(windows))]
pub fn han_fallback(_lang: &str) {}

pub fn warm_fonts() {
    use slint::fontique_012::fontique::{FallbackKey, GenericFamily, Script, SourceKind};
    let mut c = slint::fontique_012::shared_collection();
    zp::rt::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        zp::rt::spawn_blocking(move || {
            let mut ids: Vec<_> = c.generic_families(GenericFamily::SansSerif).collect();
            ids.extend(c.generic_families(GenericFamily::Emoji));
            for script in [b"Hani", b"Hira", b"Kana", b"Hang", b"Cyrl", b"Grek", b"Arab", b"Hebr", b"Thai", b"Deva"] {
                ids.extend(c.fallback_families(FallbackKey::new(Script::from_bytes(*script), None)));
            }
            for font in ids.into_iter().filter_map(|id| c.family(id)).flat_map(|f| f.fonts().to_vec()) {
                if let SourceKind::Path(path) = font.source().kind() {
                    let _ = std::fs::File::open(path);
                }
            }
        });
    });
}

pub const PIXEL_FONT: &str = "Zenith Pixel";

pub fn register_pixel_font() -> &'static str {
    use slint::fontique_012::fontique::{FontInfoOverride, FontWeight};
    thread_local! {
        static DONE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }
    if let Some(ok) = DONE.get() {
        return if ok { PIXEL_FONT } else { "Tahoma" };
    }
    let mut c = slint::fontique_012::shared_collection();
    let mut load = |family: &str, weight: f32| {
        let id = c.family_id(family)?;
        let info = c.family(id)?;
        let w = FontWeight::new(weight);
        let font = info.match_index(Default::default(), Default::default(), w, false)?;
        info.fonts().get(font)?.load(None).map(|blob| (blob, w))
    };
    let faces = [("Microsoft Sans Serif", 400.0), ("Tahoma", 700.0)].map(|(f, w)| load(f, w));
    let ok = faces.iter().all(Option::is_some);
    for (blob, weight) in faces.into_iter().flatten().filter(|_| ok) {
        let info = FontInfoOverride {
            family_name: Some(PIXEL_FONT),
            weight: Some(weight),
            ..Default::default()
        };
        c.register_fonts(blob, Some(info));
    }
    DONE.set(Some(ok));
    if ok {
        PIXEL_FONT
    } else {
        "Tahoma"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_follow_the_skin_sheets() {
        let mut t = Tokens::dark(None);
        Skin::Coral.surfaces(&mut t);
        let c = t.bar.to_slint();
        assert_eq!((c.red(), c.green(), c.blue()), (40, 40, 42));
        assert_eq!(t.text_secondary.to_slint().alpha(), 163);
        let mut t = Tokens::light(None);
        Skin::Pixel.surfaces(&mut t);
        assert_eq!(t.bar.to_slint().red(), 192);
        assert_eq!(t.bg.to_slint().red(), 255);
        assert_eq!(t.shade, 0.0);
        let mut t = Tokens::dark(None);
        let before = t.bg;
        Skin::Zenith.surfaces(&mut t);
        assert_eq!(t.bg, before);
    }
}
