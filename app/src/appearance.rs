// Wygląd z ustawień: motyw, kolory, palety, akcent systemu i kolory z okładki.
use crate::theme::{self, clamp_l, rgb, Rgba, Tokens};
use crate::ui::{AppWindow, Theme};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use zenith_player_lib::{self as zp, prefs};

// kolor przycisków, akcent i barwa paneli
const PALETTES: [(&str, u32, u32, u32); 43] = [
    ("miku", 0x39c5bb, 0xe12885, 0x1fa39a),
    ("teto", 0xe8455f, 0xff9aa8, 0xa32a44),
    ("rinlen", 0xffcc11, 0xff8a3d, 0xb8860b),
    ("luka", 0xffa9c6, 0xe8b04b, 0xb04a78),
    ("kaito", 0x4d8dff, 0x39d0e6, 0x1c4fb8),
    ("meiko", 0xf0524a, 0xe0a06a, 0x8c2a20),
    ("gumi", 0x9bd24a, 0xff9a3c, 0x4f8f22),
    ("aurora", 0x5ef2b0, 0x8f8bff, 0x0f7a6a),
    ("nocturne", 0x9aa5ff, 0xc98bff, 0x3236a0),
    ("sakura", 0xffb3d1, 0xff6f9f, 0xc2608f),
    ("neon", 0xff4fd8, 0x3df0ff, 0x6a1fb8),
    ("laguna", 0x5cc8ff, 0x2dd4bf, 0x0b6390),
    ("magma", 0xff8a4c, 0xff4d4d, 0x9c3010),
    ("matcha", 0xb9d48f, 0x7fb069, 0x5f7f3a),
    ("espresso", 0xe2b98a, 0xc98b5a, 0x7d4d28),
    ("lavanda", 0xcdbcff, 0xa78bfa, 0x6d5bb0),
    ("cola", 0xff5d73, 0xd9896a, 0x641826),
    ("terminal", 0x5dff7a, 0xb6ff5d, 0x127a2e),
    ("mango", 0xffc04d, 0xff7a59, 0xa0660f),
    ("kobalt", 0x7fa6ff, 0x4df0d0, 0x1f3fb0),
    ("candy", 0x9be7ff, 0xffa6e6, 0xa85fd0),
    ("titan", 0xc7d2df, 0x86a8cc, 0x5d6f86),
    ("rubin", 0xff8a9c, 0xe0245e, 0x7a0f35),
    ("topaz", 0xffd27a, 0xf2a541, 0x8a5a12),
    ("jade", 0x7fe3b4, 0x24b47e, 0x0f6b4c),
    ("indigo", 0xa9b1ff, 0x5a63e0, 0x1d1f66),
    ("opal", 0xd9f0ea, 0xf2b6c6, 0x5f8f8a),
    ("onyx", 0xe4e6ea, 0x9aa0aa, 0x3d4046),
    ("plum", 0xe0a8e8, 0xa855c7, 0x5c2370),
    ("sahara", 0xf0dcb0, 0xd9a85c, 0x9a7434),
    ("bonsai", 0xb5dba0, 0x5aa469, 0x2f5d3a),
    ("polar", 0xdaf3ff, 0x8fd0f0, 0x3a7ea1),
    ("sorbet", 0xffc9b0, 0xff8fa3, 0xb0566a),
    ("limetta", 0xdcf56e, 0xa4dd3a, 0x5e7d12),
    ("denim", 0xa9c4e8, 0x6b93cc, 0x34557f),
    ("velvet", 0xf59ad0, 0xc2328f, 0x6d1450),
    ("tundra", 0xc6d3c4, 0x93ab97, 0x55685a),
    ("nova", 0xffd9f2, 0xff7ac6, 0x43208a),
    ("retro", 0xffb26b, 0x2ec4b6, 0x8c3f1d),
    ("paprika", 0xff9b70, 0xe2452f, 0x86240f),
    ("tropic", 0xffe066, 0x00c2a8, 0x0a7d74),
    ("eclipse", 0xffc857, 0x7d5fff, 0x2a1a5e),
    ("starred", 0xffe08a, 0xffc93c, 0x1c2c6b),
];
/// Ostatnia paleta; kafelek pokazuje się dopiero po odebraniu w ustawieniach.
pub const STARRED: &str = "starred";
/// „1”, gdy motyw „Starred” został odebrany; klucz `zenith_*` wchodzi do kopii ustawień.
pub const STARRED_OWNED: &str = "zenith_starred";

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    // kolor okładki po mainColor/vividColor albo średniej; None to brak okładki lub sama czerń i biel
    static COVER: Cell<Option<[u8; 3]>> = const { Cell::new(None) };
    // druga barwa tej samej okładki, dla przycisku „Kolory z tej piosenki”
    static COVER_2: Cell<Option<[u8; 3]>> = const { Cell::new(None) };
    // motyw systemu z winit; None, zanim okno go poda
    static SYSTEM_LIGHT: Cell<Option<bool>> = const { Cell::new(None) };
    // wiersze grającego utworu są po wietnamsku
    static VIETNAMESE: Cell<bool> = const { Cell::new(false) };
    static SYSTEM_ACCENT: RefCell<Option<Option<Rgba>>> = const { RefCell::new(None) };
}

fn hex(s: &str) -> Option<Rgba> {
    let d = s.trim().strip_prefix('#')?;
    (d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| rgb(u32::from_str_radix(d, 16).unwrap_or(0)))
}

fn stored(key: &str) -> Option<Rgba> {
    prefs::value(key).as_deref().and_then(hex)
}

pub fn is_light() -> bool {
    match prefs::value("zenith_theme").as_deref() {
        Some("light") => true,
        // zenith_theme_light to ostatni wynik z okna webowego, zanim winit poda motyw systemu
        Some("system") => SYSTEM_LIGHT
            .get()
            .unwrap_or_else(|| prefs::value("zenith_theme_light").as_deref() == Some("1")),
        _ => false,
    }
}

fn palette(source: &str) -> Option<(Rgba, Rgba, Rgba)> {
    PALETTES
        .iter()
        .find(|p| p.0 == source)
        .map(|p| (rgb(p.1), rgb(p.2), rgb(p.3)))
}

pub fn source() -> String {
    let v = prefs::value("zenith_color_source").unwrap_or_default();
    match v.as_str() {
        "cover" | "system" => v,
        s if palette(s).is_some() => v,
        _ => "own".into(),
    }
}

fn system_accent() -> Option<Rgba> {
    if let Some(known) = SYSTEM_ACCENT.with(|c| *c.borrow()) {
        return known;
    }
    let keep = |got: Option<String>| {
        let c = got.as_deref().and_then(hex).or_else(|| stored("zenith_system_accent"));
        SYSTEM_ACCENT.set(Some(c));
        c
    };
    if cfg!(windows) {
        return keep(zp::system_accent());
    }
    // portal pulpitu na Linuksie wstaje nawet kilkanaście sekund, a okno by przez ten czas stało
    zp::rt::spawn_blocking(move || {
        let got = zp::system_accent();
        let _ = slint::invoke_from_event_loop(move || {
            keep(got);
            repaint();
        });
    });
    keep(None)
}

fn hex_of(c: Rgba) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

const PALETTE_NAMES: [&str; 43] = [
    "Hatsune Miku", "Kasane Teto", "Kagamine Rin & Len", "Megurine Luka", "KAITO", "MEIKO", "GUMI",
    "Aurora", "Nocturne", "Sakura", "Neon", "Laguna", "Magma", "Matcha", "Espresso", "Lavanda", "Cola",
    "Terminal", "Mango", "Kobalt", "Candy", "Titan",
    "Rubin", "Topaz", "Jade", "Indigo", "Opal", "Onyx", "Plum", "Sahara", "Bonsai", "Polar",
    "Sorbet", "Limetta", "Denim", "Velvet", "Tundra", "Nova", "Retro", "Paprika", "Tropic", "Eclipse", "Starred",
];

/// Kafelki „Źródło kolorów”: własne, okładka, system i palety (barwa, przyciski, akcent).
pub fn color_tiles() -> Vec<crate::ui::SetTile> {
    let tr = |k: &str| zp::i18n::current().get(k).to_string();
    let src = source();
    let plain = |id: &str, key: &str| crate::ui::SetTile {
        name: tr(key).into(),
        on: src == id,
        ..Default::default()
    };
    let color = |c: Rgba| slint::Color::from_argb_f32(1.0, c.r, c.g, c.b);
    // próbka pokazuje oba własne kolory, a bez nich domyślne stylu
    let mine = |primary| {
        let key = if primary { "zenith_color_primary" } else { "zenith_color_secondary" };
        stored(key).or_else(|| hex(&default_color(primary))).map(color).unwrap_or_default()
    };
    let own = crate::ui::SetTile {
        a: color(rgb(if is_light() { 0xffffff } else { 0x0b0d14 })),
        b: mine(true),
        c: mine(false),
        swatch: true,
        ..plain("own", "colorSourceOwn")
    };
    let mut out = vec![
        own,
        plain("cover", "colorSourceCover"),
        plain("system", "colorSourceSystem"),
    ];
    out.extend(PALETTES.iter().zip(PALETTE_NAMES).map(|(p, name)| crate::ui::SetTile {
        name: name.into(),
        a: color(rgb(p.3)),
        b: color(rgb(p.1)),
        c: color(rgb(p.2)),
        swatch: true,
        on: src == p.0,
        ..Default::default()
    }));
    if prefs::value(STARRED_OWNED).is_none() {
        out.pop();
    }
    out
}

/// Kolory przycisków z palet, gotowe do wzięcia we własnym kolorze; więcej rzędów nie mieści się w niskim oknie.
pub fn ready_colors() -> impl Iterator<Item = slint::Color> {
    PALETTES.iter().take(22).map(|p| rgb(p.1).to_slint())
}

/// Kolor, którego prawie nie widać na tle okna: kontrast poniżej 3:1.
pub fn faint(primary: bool, c: slint::Color) -> bool {
    let c = to_rgba([c.red(), c.green(), c.blue()]);
    let lum = |c: Rgba| luminance([c.r, c.g, c.b].map(|v| f64::from(v) * 255.0)) + 0.05;
    let (a, b) = (lum(if primary { c } else { lighten(c) }), lum(tokens().bg));
    a.max(b) / a.min(b) < 3.0
}

/// Miniatura stylu okna w barwach, które miałby teraz (motyw i paleta bez zmian).
pub fn skin_tile(id: &str, name: String) -> crate::ui::SetTile {
    use crate::skin::{of, read, Skin};
    let skin = of(Some(id));
    let t = tokens_with(skin, is_light(), &source());
    crate::ui::SetTile {
        name: name.into(),
        on: skin == read(),
        a: t.bg.to_slint(),
        b: t.bar.to_slint(),
        c: t.primary.to_slint(),
        ink: t.text_primary.to_slint(),
        round: match skin {
            Skin::Pixel | Skin::Mono | Skin::Blueprint => 0.0,
            Skin::Brut => 0.4,
            Skin::Hifi => 0.3,
            Skin::Glass => 1.2,
            Skin::Mochi => 1.4,
            _ => 1.0,
        },
        // „Zenith Pixel” rejestruje się dopiero przy włączonej skórce
        font: if skin == Skin::Pixel { "Tahoma" } else { skin.font().unwrap_or("Segoe UI Variable Display") }.into(),
        ..Default::default()
    }
}

/// Id kafelka `i` z color_tiles.
pub fn tile_source(i: usize) -> Option<&'static str> {
    ["own", "cover", "system"]
        .get(i)
        .copied()
        .or_else(|| PALETTES.get(i.checked_sub(3)?).map(|p| p.0))
}

/// Kolor, który zamiast własnego daje gotowy motyw, system albo okładka.
pub fn given_color(primary: bool) -> Option<String> {
    let src = source();
    let c = match palette(&src) {
        Some(p) => Some(if primary { p.0 } else { p.1 }),
        None if src == "system" && !primary => system_accent(),
        None if src == "cover" && !primary => COVER.get().map(to_rgba),
        None => None,
    };
    c.map(hex_of)
}

/// Barwa, którą mają teraz panele okna.
pub fn tint() -> Option<String> {
    match palette(&source()) {
        Some(p) => Some(hex_of(p.2)),
        None => given_color(false).or_else(|| stored(crate::colors::TINT).map(hex_of)),
    }
}

/// Kolor stylu, a bez niego biel albo granat i #4d8cff.
pub fn default_color(primary: bool) -> String {
    let own = crate::skin::read().colors(is_light());
    let c = match (primary, own) {
        (true, Some(c)) => c.0,
        (false, Some(c)) => c.2,
        (true, None) if is_light() => rgb(0x161a29),
        (true, None) => rgb(0xffffff),
        (false, None) => rgb(0x4d8cff),
    };
    hex_of(c)
}

/// Kolory z okładki: gdy źródłem jest okładka albo działa poświata, a gotowa paleta ich nie zastępuje.
pub fn cover_applies() -> bool {
    let src = source();
    src == "cover" || (prefs::plugin_on("ambient-glow") && palette(&src).is_none())
}

fn glow_on() -> bool {
    prefs::plugin_on("ambient-glow")
}

fn mixc(c: [u8; 3], to: f32, k: [f32; 3]) -> Rgba {
    let m = |v: u8, k: f32| (f32::from(v) + (to - f32::from(v)) * k).round() / 255.0;
    Rgba {
        r: m(c[0], k[0]),
        g: m(c[1], k[1]),
        b: m(c[2], k[2]),
        a: 1.0,
    }
}

fn to_rgba(c: [u8; 3]) -> Rgba {
    mixc(c, 0.0, [0.0; 3])
}

/// lighten: 72% koloru i 28% bieli, jak --user-accent z drugiego koloru.
fn lighten(c: Rgba) -> Rgba {
    let m = |v: f32| ((v * 255.0 * 0.72 + 255.0 * 0.28).round()) / 255.0;
    Rgba {
        r: m(c.r),
        g: m(c.g),
        b: m(c.b),
        a: 1.0,
    }
}

fn hsl_parts(c: Rgba) -> (f64, f64) {
    let (r, g, b) = (f64::from(c.r), f64::from(c.g), f64::from(c.b));
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let l = max - d / 2.0;
    if d == 0.0 {
        return (0.0, 0.0);
    }
    let h = if max == r {
        (g - b) / d + 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0) % 360.0, d / (1.0 - (2.0 * l - 1.0).abs()))
}

fn luminance(rgb: [f64; 3]) -> f64 {
    let lin = |v: f64| {
        if v <= 10.0 {
            v / 3295.0
        } else {
            ((v / 255.0 + 0.055) / 1.055).powf(2.4)
        }
    };
    lin(rgb[0]) * 0.2126 + lin(rgb[1]) * 0.7152 + lin(rgb[2]) * 0.0722
}

/// Barwa dla jednej powierzchni; jasność zostaje prawie taka sama, więc tekst zostaje czytelny.
pub fn tint_surface(surface: Rgba, tint: Rgba, light: bool) -> Rgba {
    let (h, s) = hsl_parts(tint);
    let rgb = [surface.r, surface.g, surface.b].map(|v| (f64::from(v) * 255.0).round());
    let at = |l: f64| {
        let a = s.min(1.0) * 0.8 * l.min(1.0 - l);
        [0.0, 8.0, 4.0].map(|n: f64| {
            let k = (n + h / 30.0) % 12.0;
            (255.0 * (l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))).round()
        })
    };
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let mut l = (max + min) / 510.0 + if light { -0.02 } else { 0.02 };
    let was = luminance(rgb);
    if light {
        while l < 1.0 && luminance(at(l)) < was * 0.96 {
            l += 0.004;
        }
    } else {
        while l > 0.02 && luminance(at(l)) > was.max(0.004) {
            l -= 0.004;
        }
    }
    let [r, g, b] = at(l).map(|v| (v.clamp(0.0, 255.0) / 255.0) as f32);
    Rgba {
        r,
        g,
        b,
        a: surface.a,
    }
}

/// Tokeny motywu z ustawień, skórki i okładki.
pub fn tokens() -> Tokens {
    tokens_for(is_light())
}

fn tokens_for(light: bool) -> Tokens {
    tokens_with(crate::skin::read(), light, &source())
}

/// Tokeny dowolnego stylu, trybu i źródła kolorów, także do miniatur wyboru.
pub fn tokens_with(skin: crate::skin::Skin, light: bool, src: &str) -> Tokens {
    let own = skin.colors(light);
    let pal = palette(src);
    let sys = if src == "system" {
        system_accent()
    } else {
        None
    };
    let secondary = pal
        .map(|p| p.1)
        .or(sys)
        .or_else(|| stored("zenith_color_secondary"));
    let primary = pal
        .map(|p| p.0)
        .or_else(|| stored("zenith_color_primary"))
        .or(own.map(|c| c.0));
    let cover = COVER.get().filter(|_| cover_applies());
    // --cover-accent wygrywa z --user-accent: lekko rozjaśniona okładka i jej przyciemniona wersja
    let accent = cover
        .map(|c| (mixc(c, 255.0, [0.15, 0.12, 0.1]), mixc(c, 0.0, [0.25; 3])))
        .or_else(|| secondary.map(|s| (lighten(s), s)))
        .or(own.map(|c| (c.1, c.2)));
    let mut t = if light {
        Tokens::light(accent)
    } else {
        Tokens::dark(accent)
    };
    // paleta i okładka barwią powierzchnie skórki, więc skórka idzie pierwsza
    skin.surfaces(&mut t);
    // niebieski papier jest jaśniejszy od innych ciemnych teł, więc barwy na nim też
    let floor = if skin == crate::skin::Skin::Blueprint { 0.74 } else { 0.66 };
    if let Some(p) = primary {
        t.primary = if light {
            clamp_l(p, 0.0, 0.5)
        } else {
            clamp_l(p, floor, 1.0)
        };
    }
    if !light {
        t.accent_1 = clamp_l(t.accent_1, floor, 1.0);
    }
    let tint = match src {
        "cover" => cover.map(to_rgba),
        "system" => sys,
        _ => pal.map(|p| p.2).or_else(|| stored(crate::colors::TINT)),
    };
    if let Some(tint) = tint {
        for s in [
            &mut t.bg,
            &mut t.bg_low,
            &mut t.bar,
            &mut t.raised,
            &mut t.raised_2,
        ] {
            *s = tint_surface(*s, tint, light);
        }
    }
    t
}

/// Poświata z okładki: elipsa 85% × 60% u góry okna, kolor znika na 72% promienia.
fn ambient_image(c: [u8; 3], strength: f32) -> Image {
    // gradient jest gładki, więc wystarczy mały obraz rozciągnięty na okno
    let (w, h) = (128u32, 80u32);
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    for (i, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % w) as f32 + 0.5;
        let y = (i as u32 / w) as f32 + 0.5;
        let dx = (x / w as f32 - 0.5) / 0.85;
        let dy = (y / h as f32) / 0.6;
        let t = (dx * dx + dy * dy).sqrt() / 0.72;
        let a = (strength * (1.0 - t).max(0.0) * 255.0).round() as u8;
        *px = Rgba8Pixel {
            r: c[0],
            g: c[1],
            b: c[2],
            a,
        };
    }
    Image::from_rgba8(buf)
}

/// Nakłada tokeny i tła na okno.
pub fn paint(window: &AppWindow, t: &Tokens) {
    use crate::skin::Skin;
    let own = matches!(crate::skin::read(), Skin::Glass | Skin::Hifi | Skin::Mochi | Skin::Blueprint).then(|| {
        let hex = |c: Rgba| [c.r, c.g, c.b].iter().fold(0, |n, v| n << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32);
        (hex(t.raised_2), hex(theme::mix(t.text_primary, 0.4, t.raised_2)))
    });
    crate::covers::dress_empty(own);
    paint_theme(&window.global::<Theme>(), t);
    crate::mini::retheme(t);
    crate::overlay::retheme(t);
}

/// Dwie barwy grającej okładki jako #rrggbb; None, gdy nic nie gra albo okładki jeszcze nie ma.
pub fn cover_pair() -> Option<[String; 2]> {
    Some([COVER.get()?, COVER_2.get()?].map(|c| hex_of(to_rgba(c))))
}

/// Kolor okładki do poświaty mini okna, także gdy motyw jej nie używa.
pub fn cover_rgb() -> Option<[u8; 3]> {
    COVER.get()
}

/// Ten sam motyw dla każdego okna: globalne Slinta są osobne w każdym oknie.
pub fn paint_theme(g: &Theme, t: &Tokens) {
    g.set_dark(t.dark);
    g.set_rtl(i_slint_core::mirrored());
    g.set_ink(t.ink.to_slint());
    g.set_shade(t.shade);
    g.set_lift(t.lift);
    g.set_bg(t.bg.to_slint());
    g.set_bg_low(t.bg_low.to_slint());
    g.set_bar(t.bar.to_slint());
    g.set_raised(t.raised.to_slint());
    g.set_raised_2(t.raised_2.to_slint());
    g.set_text_strong(t.text_strong.to_slint());
    g.set_text_primary(t.text_primary.to_slint());
    g.set_text_secondary(t.text_secondary.to_slint());
    g.set_text_muted(t.text_muted.to_slint());
    g.set_danger(t.danger.to_slint());
    g.set_ok(t.ok.to_slint());
    g.set_warn(t.warn.to_slint());
    g.set_primary(t.primary.to_slint());
    g.set_on_primary(t.on_primary.to_slint());
    let edge = rgb(if t.dark { 0 } else { 0xffffff });
    g.set_primary_2(theme::mix(t.primary, 0.87, edge).to_slint());
    g.set_accent_1(t.accent_1.to_slint());
    g.set_accent_2(t.accent_2.to_slint());
    g.set_accent_fill(t.accent_fill.to_slint());
    g.set_on_accent(t.on_accent.to_slint());
    let n = if t.dark { t.clone() } else { tokens_for(false) };
    let plain = crate::skin::read() == crate::skin::Skin::Zenith;
    g.set_night(crate::ui::Night {
        bg: n.bg.to_slint(),
        // --rich-black-2: skórki mają własny, nieprzezroczysty
        card: if plain { rgb(0x14161c).alpha(0.98) } else { n.bar }.to_slint(),
        ink: n.ink.to_slint(),
        text: n.text_primary.to_slint(),
        soft: n.text_secondary.to_slint(),
        muted: n.text_muted.to_slint(),
        accent_1: n.accent_1.to_slint(),
        accent_2: n.accent_2.to_slint(),
        on_accent: n.on_accent.to_slint(),
        primary: n.primary.to_slint(),
        on_primary: n.on_primary.to_slint(),
    });
    let cover = COVER.get().filter(|_| cover_applies());
    let pal = palette(&source()).is_some();
    let skin = crate::skin::read();
    g.set_skin(skin.name().into());
    g.set_look(skin.look().into());
    // --glass-fill: Mica 0,45, Acrylic 0,68 (DWMSBT_MAINWINDOW 2, DWMSBT_TRANSIENTWINDOW 3)
    let fill = match zp::window_glass() {
        Some(2) => 0.45,
        Some(_) => 0.68,
        None => 0.0,
    };
    g.set_glass(fill);
    g.set_text_boost(match (skin, t.dark) {
        (crate::skin::Skin::Contrast, _) => 0.8,
        (_, false) => 0.2,
        _ => 0.0,
    });
    // tło z ciemną nakładką; paleta i okładka mają własne warianty
    let (glass, over) = match (cover.is_some(), pal) {
        (true, _) => ([0.94, 0.98], [0.12, 0.75]),
        (_, true) => ([1.0, 1.0], [0.4, 0.85]),
        _ => ([0.94, 0.98], [0.4, 0.85]),
    };
    // własne barwy użytkownika barwią też scenę stylu
    let own_colors = [crate::colors::PRIMARY, "zenith_color_secondary", crate::colors::TINT];
    let tinted = pal || cover.is_some() || source() == "system" || own_colors.iter().any(|k| stored(k).is_some());
    g.set_tinted(tinted);
    g.set_frost(crate::pane::frost());
    let back = match (fill > 0.0, skin.backdrop(t)) {
        (true, _) => theme::glass_backdrop(t, fill, cover.is_some()),
        (false, Some(stops)) => stops,
        (false, None) => theme::backdrop(t, glass, over),
    };
    let back: Vec<slint::Color> = back.iter().map(|c| c.to_slint()).collect();
    g.set_back(slint::ModelRc::new(slint::VecModel::from(back)));
    // nieprzezroczysta nakładka skórki zakrywa poświaty; przy materiale za oknem zostaje tylko ta z okładki
    let plain = skin == crate::skin::Skin::Zenith && fill == 0.0;
    g.set_palette(pal && cover.is_none() && plain);
    g.set_cover_theme(cover.is_some() && (plain || fill > 0.0));
    let glow = cover.filter(|_| glow_on());
    let strength = crate::plugin_opts::level("ambient-glow:strength") as f32;
    g.set_ambient(glow.map(|c| ambient_image(c, strength)).unwrap_or_default());
    g.set_mesh_1(
        glow.map_or(Rgba::default(), |c| to_rgba(c).alpha(0.24))
            .to_slint(),
    );
    g.set_mesh_2(
        glow.map_or(Rgba::default(), |c| mixc(c, 255.0, [0.3; 3]).alpha(0.12))
            .to_slint(),
    );
    let saved = |key: &str| -> String {
        let name = prefs::value(key).unwrap_or_default();
        name.chars().filter(|c| c.is_alphanumeric() || " .+&_-".contains(*c)).take(80).collect()
    };
    let font = saved(crate::pick::FONT);
    let sung = saved(crate::pick::LYRICS_FONT);
    // --user-font wygrywa z --skin-font, a ta z domyślną; tekst piosenek ma własną domyślną (Outfit)
    let own = match skin {
        crate::skin::Skin::Pixel => Some(crate::skin::register_pixel_font()),
        // Georgia nie ma liter wietnamskich i składała je z osobnych, rozsuniętych znaków
        crate::skin::Skin::Gazette if cfg!(windows) && zp::innertube::native_lang() == "vi" => Some("Cambria"),
        s => s.font(),
    };
    let vietnamese = VIETNAMESE.get() || zp::innertube::native_lang() == "vi";
    skin.load_fonts();
    let picked = Some(font.trim()).filter(|f| !f.is_empty());
    // z krojów stylów komplet liter wietnamskich ma tylko Nunito
    let head = skin.head_font().filter(|f| picked.is_none() && (*f == skin.font().unwrap_or("") || zp::innertube::native_lang() != "vi"));
    let font = picked.or(own);
    let window_font = font.unwrap_or("Segoe UI Variable Display");
    g.set_font(window_font.into());
    g.set_head_on(head.is_some());
    g.set_head_font(head.unwrap_or(window_font).into());
    let lyrics = if vietnamese { "Be Vietnam Pro" } else { "Outfit" };
    let own_sung = if picked.is_none() { skin.sung_font() } else { None };
    let own_sung = own_sung.map(|f| if vietnamese && skin != crate::skin::Skin::Mochi { lyrics } else { f });
    let sung = Some(sung.trim()).filter(|f| !f.is_empty()).or(own_sung).or(font);
    g.set_lyrics_font(sung.unwrap_or(lyrics).into());
}

/// Litery, których nie ma Outfit, a ma je Be Vietnam Pro.
pub fn vietnamese(text: &str) -> bool {
    text.contains(|c| matches!(c, '\u{1ea0}'..='\u{1ef9}' | 'ơ' | 'Ơ' | 'ư' | 'Ư'))
}

/// Outfit nie ma liter wietnamskich, a pojedyncze litery z innego kroju w środku słowa rażą, więc krój zmienia cały tekst.
pub fn lyrics_script<'a>(lines: impl IntoIterator<Item = &'a str>) {
    let on = lines.into_iter().any(vietnamese);
    if VIETNAMESE.replace(on) != on {
        repaint();
    }
}

pub fn repaint() {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        // scena odtwarzacza jest ciemna w każdym motywie, a małe okna zostają w swoim
        let t = tokens_for(!crate::cinema::stage() && is_light());
        paint(&w, &t);
        crate::brand::retheme(&w, &t);
        crate::pane::refresh(&w);
        crate::playerview::retitle(&w);
    }
}

/// Motyw systemu z winit (start i ThemeChanged); liczy się tylko przy ustawieniu „jak w systemie”.
pub fn system_theme(light: bool) {
    if SYSTEM_LIGHT.replace(Some(light)) != Some(light)
        && prefs::value("zenith_theme").as_deref() == Some("system")
    {
        repaint();
    }
}

/// Najmocniejsza barwa w 12 przedziałach z sąsiadami; szare okładki nie mają akcentu.
pub fn main_color(px: &[u8]) -> Option<[f64; 3]> {
    let bins = hues(px);
    let best = strongest(&bins, 0..HUES)?;
    let [.., n] = wide(&bins, best);
    (n >= (px.len() / 4) as f64 / 100.0).then(|| mean(wide(&bins, best)))
}

const HUES: usize = 12;

fn hues(px: &[u8]) -> [[f64; 4]; HUES] {
    let mut bins = [[0.0f64; 4]; HUES];
    for p in px.as_chunks::<4>().0 {
        let [r, g, b, a] = [p[0], p[1], p[2], p[3]].map(f64::from);
        let max = r.max(g).max(b);
        let d = max - r.min(g).min(b);
        if a < 40.0 || max < 40.0 || d == 0.0 {
            continue;
        }
        let h = hue(r, g, b, max, d);
        let w = (d / max).powi(2);
        let bin = &mut bins[(h / 6.0 * HUES as f64).round() as usize % HUES];
        for (k, v) in [r, g, b, 1.0].into_iter().enumerate() {
            bin[k] += v * w;
        }
    }
    bins
}

/// Przedział razem z oboma sąsiadami.
fn wide(bins: &[[f64; 4]; HUES], i: usize) -> [f64; 4] {
    let (a, b, c) = (bins[i], bins[(i + 1) % HUES], bins[(i + HUES - 1) % HUES]);
    [0, 1, 2, 3].map(|k| a[k] + b[k] + c[k])
}

fn strongest(bins: &[[f64; 4]; HUES], of: impl Iterator<Item = usize>) -> Option<usize> {
    of.fold(None, |best: Option<usize>, i| match best {
        Some(b) if wide(bins, i)[3] <= wide(bins, b)[3] => best,
        _ => Some(i),
    })
}

fn mean(c: [f64; 4]) -> [f64; 3] {
    [0, 1, 2].map(|k| (c[k] / c[3]).round())
}

/// Druga barwa okładki: najmocniejsza co najmniej 90° od głównej, a bez takiej jaśniejszy odcień głównej.
pub fn second_color(px: &[u8]) -> Option<[u8; 3]> {
    let main = cover_color(px)?;
    let bins = hues(px);
    let far = main_color(px).and_then(|_| {
        let best = strongest(&bins, 0..HUES)?;
        let i = strongest(&bins, (3..=HUES - 3).map(|k| (best + k) % HUES))?;
        let c = wide(&bins, i);
        (c[3] >= wide(&bins, best)[3] * 0.06).then(|| clean(mean(c)))
    });
    Some(far.map_or_else(|| main.map(|v| v + ((255 - v) as f32 * 0.45) as u8), |c| c.map(|v| v.clamp(0.0, 255.0) as u8)))
}

/// Sam kolor z ciemnej okładki jest na akcencie brudny, więc idzie do połowy w stronę czystej barwy.
fn clean(m: [f64; 3]) -> [f64; 3] {
    vivid_color(m).map_or(m, |v| [0, 1, 2].map(|i| (m[i] + (v[i] - m[i]) * 0.5).round()))
}

fn hue(r: f64, g: f64, b: f64, max: f64, d: f64) -> f64 {
    if max == r {
        ((g - b) / d + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    }
}

/// Ten sam odcień z nasyceniem co najmniej 0,8 i pełną jasnością.
pub fn vivid_color(c: [f64; 3]) -> Option<[f64; 3]> {
    let [r, g, b] = c;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max == 0.0 || (max - min) / max < 0.08 {
        return None;
    }
    let d = max - min;
    let h = hue(r, g, b, max, d);
    let s = ((max - min) / max).max(0.8);
    let x = 1.0 - ((h % 2.0) - 1.0).abs();
    let pick = [
        [1.0, x, 0.0],
        [x, 1.0, 0.0],
        [0.0, 1.0, x],
        [0.0, x, 1.0],
        [x, 0.0, 1.0],
        [1.0, 0.0, x],
    ];
    let [cr, cg, cb] = pick[h.floor() as usize % 6];
    Some([cr, cg, cb].map(|v| (255.0 * (1.0 - s + s * v)).round()))
}

/// Średnia bez prawie czarnych i białych pikseli, rozjaśniona do połowy, żeby szary nie wyglądał na wyłączony.
fn average_of(px: &[u8]) -> Option<[f64; 3]> {
    let (mut sum, mut n) = ([0.0f64; 3], 0.0);
    for p in px.as_chunks::<4>().0 {
        let [r, g, b, a] = [p[0], p[1], p[2], p[3]].map(f64::from);
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if a < 40.0 || !(24.0..=230.0).contains(&lum) {
            continue;
        }
        sum = [sum[0] + r, sum[1] + g, sum[2] + b];
        n += 1.0;
    }
    (n > 0.0).then(|| sum.map(|v| (v / n + (255.0 - v / n) * 0.5).round()))
}

/// Kolor okładki z pikseli RGBA 32 × 32.
pub fn cover_color(px: &[u8]) -> Option<[u8; 3]> {
    let color = main_color(px).filter(|m| vivid_color(*m).is_some()).map(clean).or_else(|| average_of(px));
    color.map(|c| c.map(|v| v.clamp(0.0, 255.0) as u8))
}

/// Nowa okładka grającego utworu (None: brak albo bez koloru); przelicza motyw tylko przy zmianie.
pub fn set_cover(c: Option<[u8; 3]>, second: Option<[u8; 3]>) {
    if COVER_2.replace(second).is_some() != second.is_some() {
        crate::settings::patch("colors:song", |r| r.disabled = second.is_none());
    }
    if COVER.replace(c) == c {
        return;
    }
    crate::sound::pad_led();
    if cover_applies() {
        repaint();
    }
}

/// Dioda pada: czysta barwa okładki, na pauzie 20% jasności, a bez koloru błękit.
pub fn led_color(playing: bool) -> [u8; 3] {
    let c = COVER.get().and_then(|c| vivid_color(c.map(f64::from)));
    let k = if playing { 1.0 } else { 0.2 };
    c.unwrap_or([0.0, 90.0, 255.0]).map(|v| (v * k).round() as u8)
}

/// Pierwsze nałożenie po starcie silnika (ustawienia są w bazie); tokeny bierze też logo.
pub fn install(w: &AppWindow) -> Tokens {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let t = tokens();
    paint(w, &t);
    t
}

/// Motyw systemu znany dopiero po pokazaniu okna.
pub fn after_show(w: &AppWindow) {
    use i_slint_backend_winit::WinitWindowAccessor;
    if let Some(t) = w.window().with_winit_window(|ww| ww.theme()).flatten() {
        system_theme(t == winit::window::Theme::Light);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_keeps_surface_brightness() {
        let bg = rgb(0x0a0b10);
        let t = tint_surface(bg, rgb(0x1fa39a), false);
        let y = |c: Rgba| luminance([c.r, c.g, c.b].map(|v| f64::from(v) * 255.0));
        assert!(y(t) <= y(bg).max(0.004) + 1e-9);
        assert!(t.g > t.r, "barwa Miku idzie w zieleń");
        let light = tint_surface(rgb(0xf6f7fb), rgb(0x1fa39a), true);
        assert!(y(light) >= y(rgb(0xf6f7fb)) * 0.96);
    }

    /// Tekst, przyciski i akcenty każdej palety w każdym stylu, jasno i ciemno.
    #[test]
    fn every_palette_stays_readable() {
        use crate::skin::Skin;
        let y = |c: Rgba| luminance([c.r, c.g, c.b].map(|v| f64::from(v) * 255.0));
        let ratio = |a: Rgba, b: Rgba| {
            let (a, b) = (y(a), y(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        // tekst z przezroczystością liczy się po nałożeniu na tło
        let over = |t: Rgba, bg: Rgba| {
            let m = |t: f32, b: f32, a: f32| t * a + b * (1.0 - a);
            Rgba { r: m(t.r, bg.r, t.a), g: m(t.g, bg.g, t.a), b: m(t.b, bg.b, t.a), a: 1.0 }
        };
        for id in PALETTES.iter().map(|p| p.0).chain(["own"]) {
            for skin in [
                Skin::Zenith, Skin::Coral, Skin::Fjord, Skin::Pixel, Skin::Contrast, Skin::Mono, Skin::Gazette, Skin::Brut,
                Skin::Glass, Skin::Hifi, Skin::Mochi, Skin::Blueprint,
            ] {
                for light in [false, true] {
                    let t = tokens_with(skin, light, id);
                    let at = format!("{id} {skin:?} light={light}");
                    for bg in [t.bg, t.bg_low, t.bar, t.raised] {
                        assert!(ratio(over(t.text_primary, bg), bg) >= 7.0, "tekst: {at}");
                        assert!(ratio(over(t.text_secondary, bg), bg) >= 4.5, "drugi tekst: {at}");
                        assert!(ratio(over(t.text_muted, bg), bg) >= 3.0, "cichy tekst: {at}");
                    }
                    assert!(ratio(t.primary, t.bg) >= 3.0, "przycisk na tle: {at}");
                    assert!(ratio(t.on_primary, t.primary) >= 4.5, "napis przycisku: {at}");
                    assert!(ratio(t.accent_1, t.bg) >= 3.0, "akcent na tle: {at}");
                    assert!(ratio(t.on_accent, t.accent_1) >= 4.5, "napis na akcencie: {at}");
                }
            }
        }
    }

    #[test]
    fn cover_color_picks_the_strong_hue() {
        // pół okładki czerwone, pół szare: akcent czerwony, nie brązowa średnia
        let mut px = Vec::new();
        for i in 0..1024 {
            px.extend_from_slice(if i % 2 == 0 {
                &[200, 30, 30, 255]
            } else {
                &[90, 90, 90, 255]
            });
        }
        let c = cover_color(&px).unwrap();
        assert!(c[0] > 200 && c[1] < 40, "{c:?}");
        // sama szarość: rozjaśniona średnia
        let grey: Vec<u8> = (0..1024).flat_map(|_| [100, 100, 100, 255]).collect();
        assert_eq!(cover_color(&grey), Some([178, 178, 178]));
        assert_eq!(second_color(&grey), Some([212, 212, 212]));
        // jedna barwa: drugi kolor to jej jaśniejszy odcień; z niebieskim kawałkiem jest nim niebieski
        assert!(second_color(&px).is_some_and(|c| c[0] > 200 && c[1] > 80), "{:?}", second_color(&px));
        for p in px.chunks_mut(4).step_by(8) {
            p.copy_from_slice(&[30, 40, 200, 255]);
        }
        let c = second_color(&px).unwrap();
        assert!(c[2] > 200 && c[0] < 60, "{c:?}");
    }

    #[test]
    fn pad_led_follows_the_cover() {
        assert_eq!(led_color(true), [0, 90, 255]);
        COVER.set(Some([200, 30, 30]));
        assert_eq!(led_color(true), [255, 38, 38]);
        assert_eq!(led_color(false), [51, 8, 8]);
    }
}
