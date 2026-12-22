// Karta udostępniania (plugins/shareCard.ts) i karta podsumowania (utils/recapCard.ts).
// Napisy rysuje Slint, bo tylko on ma czcionki zapasowe; tło, okładkę i falę składa tiny-skia poza wątkiem okna.
use crate::covers;
use crate::paint::{Painter, Tile};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Form, Theme};
use image::RgbImage;
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapPaint, Point, PremultipliedColorU8, Shader, SpreadMode, Stroke, Transform,
};
use serde_json::Value;
use slint::{ComponentHandle, Timer, TimerMode};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Duration;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, cover_cache, share_card};

const CARD: f32 = 1080.0;
const RECAP_H: f32 = 1350.0;
const PAD: f32 = 80.0;
const WAVE_Y: f32 = 850.0;
const WAVE_H: f32 = 120.0;
const BARS: usize = 60;
const FRAMES: usize = 24;
const FRAME_MS: u16 = 80;
const GIF_SIDE: u32 = 540;
pub const QUOTE_MAX: usize = 140;

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Biel o podanym kryciu, jak rgba(255,255,255,a) na canvasie.
fn white(a: f32) -> slint::Color {
    slint::Color::from_argb_f32(a, 1.0, 1.0, 1.0)
}

// ---------- napisy ----------

/// Napis już narysowany: lewy górny róg w pikselach obrazu.
struct Ink {
    tile: Tile,
    x: i32,
    y: i32,
}

/// Pióro canvasa: współrzędne w jednostkach karty, `k` pikseli obrazu na jednostkę.
struct Pen {
    p: Painter,
    k: f32,
    size: f32,
    out: Vec<Ink>,
}

impl Pen {
    fn new(k: f32) -> Result<Self, String> {
        Ok(Pen { p: Painter::new(k)?, k, size: 0.0, out: Vec::new() })
    }

    fn font(&mut self, size: f32, weight: i32, ink: slint::Color) {
        self.size = size;
        let t = &self.p.tile;
        t.set_font_size(size);
        t.set_weight(weight);
        t.set_tracking(0.0);
        t.set_lhf(1.0);
        t.set_ink(ink);
    }

    fn width(&self, text: &str) -> f32 {
        self.p.tile.set_text(text.into());
        self.p.tile.get_text_width()
    }

    /// fillText: `y` to linia bazowa, `at` udział szerokości po lewej (0, 0.5 albo 1 jak textAlign).
    fn put(&mut self, text: &str, x: f32, y: f32, at: f32) {
        let w = self.width(text).ceil();
        if w <= 0.0 {
            return;
        }
        self.p.tile.set_wrap_width(w);
        let tile = self.p.snapshot(w, self.p.tile.get_text_height());
        // Outfit ma wysokość liter nad linią bazową równą rozmiarowi czcionki
        let (x, y) = ((x - w * at) * self.k, (y - self.size) * self.k);
        self.out.push(Ink { tile, x: x.round() as i32, y: y.round() as i32 });
    }

    fn fit(&mut self, text: &str, x: f32, y: f32, max: f32, at: f32) {
        let text = fit_line(&|t| self.width(t), text, max);
        self.put(&text, x, y, at);
    }
}

/// fitLine: napis skrócony wielokropkiem do `max`.
fn fit_line(width: &dyn Fn(&str) -> f32, text: &str, max: f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let n = ends.partition_point(|&e| width(&format!("{}…", &text[..e])) <= max);
    format!("{}…", text[..ends[n.saturating_sub(1)]].trim_end())
}

/// wrapText: najwyżej `rows` wierszy, reszta zostaje w ostatnim i skraca ją fit_line.
fn wrap(width: &dyn Fn(&str) -> f32, text: &str, max: f32, rows: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("jest co najmniej jeden wiersz");
        let test = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if width(&test) > max && !line.is_empty() {
            lines.push(word.to_string());
        } else {
            *line = test;
        }
    }
    if lines.len() > rows {
        let rest = lines.split_off(rows - 1).join(" ");
        lines.push(rest);
    }
    lines.iter().map(|l| fit_line(width, l, max)).collect()
}

/// Napisy karty utworu; z cytatem okładka jest mniejsza, a tytuł ma jeden wiersz.
fn card_text(k: f32, title: &str, artist: &str, quote: &str) -> Result<Vec<Ink>, String> {
    let mut pen = Pen::new(k)?;
    let (y, size, rows) = if quote.is_empty() { (140.0, 480.0, 2) } else { (90.0, 360.0, 1) };
    let mut base = y + size + 80.0;
    pen.font(52.0, 700, white(1.0));
    let lines = wrap(&|t| pen.width(t), title, CARD - 120.0, rows);
    for (i, line) in lines.iter().enumerate() {
        pen.put(line, CARD / 2.0, base + i as f32 * 60.0, 0.5);
    }
    base += (lines.len() - 1) as f32 * 60.0;
    pen.font(32.0, 600, white(0.55));
    pen.fit(artist, CARD / 2.0, base + 54.0, CARD - 160.0, 0.5);
    if !quote.is_empty() {
        pen.font(36.0, 500, white(0.9));
        let lines = wrap(&|t| pen.width(t), quote, CARD - 200.0, 3);
        for (i, line) in lines.iter().enumerate() {
            pen.put(line, CARD / 2.0, base + 136.0 + i as f32 * 48.0, 0.5);
        }
    }
    pen.font(22.0, 800, white(0.35));
    pen.put("Z E N I T H", CARD / 2.0, CARD - 60.0, 0.5);
    Ok(pen.out)
}

// ---------- obraz ----------

fn tone(c: slint::Color) -> Color {
    Color::from_rgba8(c.red(), c.green(), c.blue(), c.alpha())
}

fn gradient(from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) -> Shader<'static> {
    let stops = stops.iter().map(|(at, c)| GradientStop::new(*at, *c)).collect();
    let (a, b) = (Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1));
    LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity())
        .unwrap_or(Shader::SolidColor(Color::BLACK))
}

fn ink(shader: Shader) -> Paint {
    Paint { shader, anti_alias: true, ..Paint::default() }
}

/// roundRect: prostokąt z narożnikami z łuków kwadratowych.
fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.quad_to(x + w, y, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.quad_to(x + w, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.quad_to(x, y + h, x, y + h - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}

/// Granatowe tło obu kart; `mid` to miejsce fioletu na przekątnej.
fn backdrop(map: &mut Pixmap, mid: f32, radius: f32) {
    let (w, h) = (map.width() as f32, map.height() as f32);
    let rgb = Color::from_rgba8;
    let stops = [(0.0, rgb(0x0d, 0x0e, 0x14, 255)), (mid, rgb(0x1a, 0x10, 0x30, 255)), (1.0, rgb(0x0a, 0x0b, 0x10, 255))];
    if let Some(path) = round_rect(0.0, 0.0, w, h, radius) {
        map.fill_path(&path, &ink(gradient((0.0, 0.0), (w, h), &stops)), FillRule::Winding, Transform::identity(), None);
    }
}

fn stamp(map: &mut Pixmap, inks: &[Ink]) {
    let (w, h) = (map.width() as i32, map.height() as i32);
    let px = map.pixels_mut();
    for i in inks {
        for row in 0..i.tile.h {
            for col in 0..i.tile.w {
                let (x, y) = (i.x + col, i.y + row);
                let s = i.tile.px[(row * i.tile.w + col) as usize];
                if s >> 24 == 0 || x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let d = &mut px[(y * w + x) as usize];
                let over = |sh: u32, d: u8| ((s >> sh & 255) + (u32::from(d) * (255 - (s >> 24)) + 127) / 255).min(255) as u8;
                let a = over(24, d.alpha());
                let c = [over(16, d.red()), over(8, d.green()), over(0, d.blue())].map(|c| c.min(a));
                *d = PremultipliedColorU8::from_rgba(c[0], c[1], c[2], a).unwrap_or(*d);
            }
        }
    }
}

/// drawImage z blur(60px) i kryciem 0,35: liczone w ćwierci rozdzielczości, bo rozmycie i tak gubi szczegóły.
fn shine(map: &mut Pixmap, cover: &RgbImage, x: f32, y: f32, size: f32) {
    let q = 0.25;
    let n = (map.width() as f32 * q).ceil() as usize;
    let k = map.width() as f32 / CARD * q;
    let side = ((size * k).round() as u32).max(1);
    let small = image::imageops::resize(cover, side, side, image::imageops::FilterType::Triangle);
    let (left, top) = ((x * k).round() as i32, (y * k).round() as i32);
    let mut ch = vec![vec![0f32; n * n]; 4];
    for (px, py, p) in small.enumerate_pixels() {
        let (cx, cy) = (left + px as i32, top + py as i32);
        if cx >= 0 && cy >= 0 && (cx as usize) < n && (cy as usize) < n {
            let at = cy as usize * n + cx as usize;
            for c in 0..3 {
                ch[c][at] = f32::from(p.0[c]) * 0.35;
            }
            ch[3][at] = 255.0 * 0.35;
        }
    }
    for c in &mut ch {
        *c = crate::blur::gauss(c, n, n, 60.0 * k);
    }
    let Some(mut soft) = Pixmap::new(n as u32, n as u32) else { return };
    for (i, d) in soft.pixels_mut().iter_mut().enumerate() {
        let v = |c: usize| ch[c][i].round().clamp(0.0, 255.0) as u8;
        let a = v(3);
        *d = PremultipliedColorU8::from_rgba(v(0).min(a), v(1).min(a), v(2).min(a), a).unwrap_or(*d);
    }
    let up = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    map.draw_pixmap(0, 0, soft.as_ref(), &up, Transform::from_scale(1.0 / q, 1.0 / q), None);
}

/// drawCardBase: cała karta poza falą, w boku `side`; `radius` zaokrągla podgląd w oknie.
fn base(side: u32, radius: f32, cover: Option<&RgbImage>, said: bool, inks: &[Ink]) -> Option<Pixmap> {
    let mut map = Pixmap::new(side, side)?;
    let k = side as f32 / CARD;
    backdrop(&mut map, 0.5, radius);
    let (y, size) = if said { (90.0, 360.0) } else { (140.0, 480.0) };
    let x = (CARD - size) / 2.0;
    let frame = round_rect(x * k, y * k, size * k, size * k, 28.0 * k)?;
    match cover {
        Some(c) => {
            shine(&mut map, c, x + 40.0, y - 20.0, size - 80.0);
            let px = (size * k).round().max(1.0) as u32;
            let art = covers::fit_img(c, px, px, 1.0)?;
            let mut tile = Pixmap::new(px, px)?;
            for (d, p) in tile.pixels_mut().iter_mut().zip(art.pixels()) {
                *d = PremultipliedColorU8::from_rgba(p.0[0], p.0[1], p.0[2], 255)?;
            }
            let at = Transform::from_translate((x * k).round(), (y * k).round());
            let art = Pattern::new(tile.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, at);
            map.fill_path(&frame, &ink(art), FillRule::Winding, Transform::identity(), None);
            let line = Stroke { width: 2.0 * k, ..Stroke::default() };
            map.stroke_path(&frame, &ink(Shader::SolidColor(tone(white(0.15)))), &line, Transform::identity(), None);
        }
        None => {
            let gray = ink(Shader::SolidColor(tone(white(0.06))));
            map.fill_path(&frame, &gray, FillRule::Winding, Transform::identity(), None);
        }
    }
    stamp(&mut map, inks);
    Some(map)
}

/// waveLevels: wysokości słupków 0–1; ten sam utwór ma zawsze tę samą falę, a faza 1 wraca dokładnie do 0.
fn levels(id: &str, phase: f64) -> [f64; BARS] {
    let mut seed = id.chars().fold(7u32, |s, c| s.wrapping_mul(31).wrapping_add(c as u32));
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed) / 4_294_967_296.0
    };
    std::array::from_fn(|_| {
        let (low, shift, beats) = (random(), random(), 1.0 + (random() * 3.0).floor());
        let swing = (std::f64::consts::TAU * (beats * phase + shift)).sin();
        0.1 + (0.25 + 0.75 * low) * (0.6 + 0.3 * swing)
    })
}

/// Co trzeba, żeby narysować falę: zagrana część w kolorze akcentu przechodzącym w biel.
#[derive(Clone)]
struct Wave {
    id: String,
    played: f64,
    accent: Color,
}

impl Wave {
    /// Klatka `frame` pętli, z pasem fali zaczynającym się w `top` pikselach obrazu.
    fn draw(&self, map: &mut Pixmap, k: f32, top: f32, frame: usize) {
        let (left, width) = (PAD * k, (CARD - 2.0 * PAD) * k);
        let step = width / BARS as f32;
        let on = ink(gradient((left, 0.0), (left + width, 0.0), &[(0.0, self.accent), (1.0, Color::WHITE)]));
        let off = ink(Shader::SolidColor(tone(white(0.16))));
        for (i, level) in levels(&self.id, frame as f64 / FRAMES as f64).iter().enumerate() {
            let h = (*level as f32 * WAVE_H).max(8.0) * k;
            let y = top + (WAVE_H * k - h) / 2.0;
            let Some(bar) = round_rect(left + (i as f32 + 0.2) * step, y, step * 0.6, h, 4.0 * k) else { continue };
            let played = (i as f64 + 0.5) / BARS as f64 <= self.played;
            map.fill_path(&bar, if played { &on } else { &off }, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn png(map: &Pixmap) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    // karta nie ma przezroczystych miejsc, więc kolory po przemnożeniu są te same
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(map.data(), map.width(), map.height(), image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

fn to_clipboard(map: Pixmap) -> bool {
    let (width, height) = (map.width() as usize, map.height() as usize);
    let img = arboard::ImageData { width, height, bytes: map.take().into() };
    arboard::Clipboard::new().and_then(|mut c| c.set_image(img)).is_ok()
}

/// saveCardGif: pierwsza klatka cała, następne to sam pas fali.
fn gif(name: &str, still: Pixmap, wave: &Wave) -> Result<String, String> {
    let k = GIF_SIDE as f32 / CARD;
    let (top, band) = ((WAVE_Y * k) as usize, (WAVE_H * k) as usize);
    let row = GIF_SIDE as usize * 4;
    let mut body = Vec::with_capacity(row * (GIF_SIDE as usize + (FRAMES - 1) * band));
    for i in 0..FRAMES {
        let mut map = still.clone();
        wave.draw(&mut map, k, WAVE_Y * k, i);
        body.extend_from_slice(if i == 0 { map.data() } else { &map.data()[top * row..(top + band) * row] });
    }
    let side = GIF_SIDE as usize;
    let shape = share_card::Shape { w: side, h: side, band: (top, band), delay_cs: FRAME_MS / 10 };
    share_card::save(name, &body, Some(&shape))
}

fn image(map: &Pixmap) -> slint::Image {
    slint::Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(map.data(), map.width(), map.height()))
}

// ---------- okno karty ----------

struct St {
    title: String,
    artist: String,
    wave: Wave,
    quote: String,
    // None do końca pobierania: karta bez okładki mignęłaby pustym kwadratem
    cover: Option<Option<Arc<RgbImage>>>,
    // bok podglądu w pikselach ekranu
    side: u32,
    frame: usize,
    painting: bool,
    dirty: bool,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
    static GEN: Cell<u64> = const { Cell::new(0) };
    static LOOP: Timer = Timer::default();
}

/// Karta grającego utworu; otwiera ją menu utworu przez form.rs.
pub fn open(w: &AppWindow) {
    let track = headless::current_track();
    let snap = headless::shown_snapshot();
    let d = snap.d.filter(|d| *d > 0.0);
    let text = |k: &str| track[k].as_str().unwrap_or("").to_string();
    let accent = crate::appearance::tokens().accent_base;
    let gen = GEN.get() + 1;
    GEN.set(gen);
    let st = St {
        title: text("title"),
        artist: text("artist"),
        wave: Wave {
            id: text("id"),
            played: d.map_or(0.0, |d| headless::shown_position(&snap) / d),
            accent: Color::from_rgba(accent.r, accent.g, accent.b, 1.0).unwrap_or(Color::WHITE),
        },
        quote: String::new(),
        cover: None,
        side: 0,
        frame: 0,
        painting: false,
        dirty: false,
    };
    ST.with(|s| *s.borrow_mut() = Some(st));
    let url = covers::url(&track, covers::Size::Big);
    let weak = w.as_weak();
    zp::rt::spawn(async move {
        let bytes = match url.is_empty() {
            true => None,
            false => cover_cache::get(544, url).await.ok(),
        };
        let img = bytes.and_then(|b| Some(Arc::new(image::load_from_memory(&b).ok()?.into_rgb8())));
        let _ = weak.upgrade_in_event_loop(move |w| {
            if GEN.get() == gen {
                ST.with(|s| s.borrow_mut().as_mut().map(|s| s.cover = Some(img)));
                redraw(&w);
            }
        });
    });
}

/// Zamknięcie okna zwalnia okładkę, podgląd i zatrzymuje falę.
pub fn close(w: &AppWindow) {
    if ST.with(|s| s.borrow_mut().take()).is_none() {
        return;
    }
    GEN.set(GEN.get() + 1);
    LOOP.with(Timer::stop);
    let f = w.global::<Form>();
    f.set_card(false);
    f.set_card_base(slint::Image::default());
    f.set_card_wave(slint::Image::default());
}

/// Bok podglądu w px logicznych; z układu przychodzi przy otwarciu i zmianie rozmiaru okna.
pub fn sized(w: &AppWindow, side: f32) {
    let px = (side * w.window().scale_factor()).round().max(1.0) as u32;
    let new = ST.with(|s| s.borrow_mut().as_mut().is_some_and(|s| std::mem::replace(&mut s.side, px) != px));
    if new {
        soon(w);
    }
}

pub fn quote(w: &AppWindow, text: &str) {
    ST.with(|s| s.borrow_mut().as_mut().map(|s| s.quote = text.trim().to_string()));
    soon(w);
}

/// Rysowanie napisów obraca pętlą zdarzeń, a wywołania przychodzą z układania okna i z pola tekstu.
fn soon(w: &AppWindow) {
    let weak = w.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(w) = weak.upgrade() {
            redraw(&w);
        }
    });
}

/// Napisy karty w skali `side`; poza pożyczką ST, bo rysowanie obraca pętlą zdarzeń.
fn inks(side: u32) -> Option<(Vec<Ink>, bool)> {
    let (title, artist, quote) =
        ST.with(|s| s.borrow().as_ref().map(|s| (s.title.clone(), s.artist.clone(), s.quote.clone())))?;
    match card_text(side as f32 / CARD, &title, &artist, &quote) {
        Ok(v) => Some((v, !quote.is_empty())),
        Err(e) => {
            zp::diag::warn(format!("[native] karta: {e}"));
            None
        }
    }
}

/// Podgląd od nowa; w trakcie rysowania kolejne zmiany łączą się w jedną.
fn redraw(w: &AppWindow) {
    let ready = ST.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut().filter(|s| s.side > 0)?;
        let cover = s.cover.clone()?;
        if std::mem::replace(&mut s.painting, true) {
            s.dirty = true;
            return None;
        }
        Some((s.side, cover))
    });
    let Some((side, cover)) = ready else { return };
    let gen = GEN.get();
    let radius = 16.0 * w.global::<Theme>().get_round() * w.window().scale_factor();
    let text = inks(side);
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let map = text.and_then(|(inks, said)| base(side, radius, cover.as_deref(), said, &inks));
        let _ = weak.upgrade_in_event_loop(move |w| {
            if GEN.get() != gen {
                return;
            }
            if let Some(map) = map {
                w.global::<Form>().set_card_base(image(&map));
            }
            let again = ST.with(|s| {
                let mut s = s.borrow_mut();
                let s = s.as_mut()?;
                s.painting = false;
                Some(std::mem::take(&mut s.dirty))
            });
            if again == Some(true) {
                return redraw(&w);
            }
            wave(&w);
            let weak = w.as_weak();
            LOOP.with(|t| {
                t.start(TimerMode::Repeated, Duration::from_millis(u64::from(FRAME_MS)), move || {
                    if let Some(w) = weak.upgrade().filter(|_| crate::engine::visible()) {
                        wave(&w);
                    }
                })
            });
        });
    });
}

/// Następna klatka fali podglądu: sam pas, reszta karty stoi.
fn wave(w: &AppWindow) {
    let map = ST.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        let k = s.side as f32 / CARD;
        let mut map = Pixmap::new(s.side, ((WAVE_H * k).round() as u32).max(1))?;
        s.wave.draw(&mut map, k, 0.0, s.frame);
        s.frame = (s.frame + 1) % FRAMES;
        Some(map)
    });
    if let Some(map) = map {
        w.global::<Form>().set_card_wave(image(&map));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Out {
    Copy,
    Png,
    Gif,
}

/// Kopiowanie i zapis: karta rysowana od nowa w pełnym rozmiarze, poza oknem.
pub fn export(w: &AppWindow, out: Out) {
    let side = if out == Out::Gif { GIF_SIDE } else { CARD as u32 };
    w.global::<Form>().set_busy(true);
    let got = ST.with(|s| {
        let s = s.borrow();
        let s = s.as_ref()?;
        Some((format!("{} - {}", s.artist, s.title), s.wave.clone(), s.cover.clone().flatten()))
    });
    let (Some((name, wave, cover)), Some((inks, said))) = (got, inks(side)) else {
        return w.global::<Form>().set_busy(false);
    };
    let gen = GEN.get();
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let failed = || "no card".to_string();
        let res = base(side, 0.0, cover.as_deref(), said, &inks).ok_or_else(failed).and_then(|mut map| match out {
            Out::Gif => gif(&name, map, &wave),
            _ => {
                wave.draw(&mut map, 1.0, WAVE_Y, 0);
                match out {
                    Out::Png => share_card::save(&name, &png(&map)?, None),
                    _ if to_clipboard(map) => Ok(String::new()),
                    _ => Err(String::new()),
                }
            }
        });
        let _ = weak.upgrade_in_event_loop(move |w| {
            if GEN.get() == gen {
                w.global::<Form>().set_busy(false);
            }
            match res {
                Ok(_) if out == Out::Copy => toast::push_for(&tr("shareCardCopied"), Tone::Success, 6000),
                Ok(path) => toast::push_for(&tr("pmExportSaved").replace("{path}", &path), Tone::Success, 6000),
                Err(e) if e.is_empty() => toast::push(&tr("shareCardFailed"), Tone::Error),
                Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
            }
        });
    });
}

// ---------- karta podsumowania ----------

/// Napisy generateRecapCard; `r` to odpowiedź listening_recap, `title` nagłówek widoku (np. „Twój 2026”).
fn recap_text(r: &Value, title: &str, accent: slint::Color) -> Result<Vec<Ink>, String> {
    let lang = zp::innertube::native_lang();
    let num = |k: &str| crate::icu::grouped(r[k].as_u64().unwrap_or(0), &lang);
    let full = CARD - 2.0 * PAD;
    let mut pen = Pen::new(1.0)?;
    pen.font(24.0, 800, white(0.4));
    pen.put("Z E N I T H", PAD, 110.0, 0.0);
    pen.font(76.0, 700, white(1.0));
    pen.fit(title, PAD, 210.0, full, 0.0);
    // gradient liczby nakłada recap_card na białe litery
    pen.font(150.0, 800, white(1.0));
    pen.fit(&num("minutes"), PAD, 380.0, full, 0.0);
    pen.font(36.0, 600, white(0.7));
    pen.fit(&tr("recapMinutes"), PAD, 440.0, full, 0.0);
    for (i, (key, label)) in [("plays", "recapPlays"), ("artists", "recapArtists"), ("streak", "recapStreak")].iter().enumerate() {
        let x = PAD + i as f32 * (TILE_W + 20.0) + 24.0;
        pen.font(52.0, 700, white(1.0));
        pen.fit(&num(key), x, 554.0, TILE_W - 48.0, 0.0);
        pen.font(22.0, 600, white(0.55));
        let lines = wrap(&|t| pen.width(t), &tr(label), TILE_W - 48.0, 2);
        for (j, line) in lines.iter().enumerate() {
            pen.put(line, x, 592.0 + j as f32 * 26.0, 0.0);
        }
    }
    for (head, key, name, top) in [("recapTopArtists", "topArtists", "name", 700.0), ("recapTopTracks", "topTracks", "title", 1010.0)] {
        pen.font(28.0, 700, white(0.55));
        pen.fit(&tr(head).to_uppercase(), PAD, top, full, 0.0);
        let max = full - 60.0;
        for (i, row) in r[key].as_array().into_iter().flatten().take(5).enumerate() {
            let y = top + 58.0 + i as f32 * 50.0;
            let by = row["artist"].as_str().unwrap_or("");
            pen.font(34.0, 800, accent);
            pen.put(&(i + 1).to_string(), PAD, y, 0.0);
            pen.font(34.0, 600, white(1.0));
            let max_name = if by.is_empty() { max } else { max * 0.7 };
            let shown = fit_line(&|t| pen.width(t), row[name].as_str().unwrap_or(""), max_name);
            // odstęp dwóch spacji przed wykonawcą; spacje na końcu napisu nie mają szerokości w układzie
            let used = pen.width(&shown) + pen.width("a  a") - pen.width("aa");
            pen.put(&shown, PAD + 60.0, y, 0.0);
            if !by.is_empty() {
                pen.font(30.0, 500, white(0.5));
                pen.fit(by, PAD + 60.0 + used, y, max - used, 0.0);
            }
        }
    }
    pen.font(24.0, 600, white(0.35));
    pen.put("zenithplayer.me", CARD - PAD, RECAP_H - 40.0, 1.0);
    Ok(pen.out)
}

const TILE_W: f32 = (CARD - 2.0 * PAD - 40.0) / 3.0;
// kolejność napisów w recap_text: marka, nagłówek, liczba minut
const HERO: usize = 2;

fn recap_card(mut inks: Vec<Ink>, accent: Color) -> Option<Pixmap> {
    let mut map = Pixmap::new(CARD as u32, RECAP_H as u32)?;
    backdrop(&mut map, 0.55, 0.0);
    for i in 0..3 {
        let tile = round_rect(PAD + i as f32 * (TILE_W + 20.0), 490.0, TILE_W, 150.0, 20.0)?;
        map.fill_path(&tile, &ink(Shader::SolidColor(tone(white(0.06)))), FillRule::Winding, Transform::identity(), None);
    }
    let hero = &mut inks[HERO];
    let mix = |a: f32, t: f32| a + (1.0 - a) * t;
    for (i, p) in hero.tile.px.iter_mut().enumerate() {
        let a = (*p >> 24) as f32;
        let x = hero.x as f32 + (i as i32 % hero.tile.w) as f32;
        let t = ((x - PAD) / (CARD - 2.0 * PAD)).clamp(0.0, 1.0);
        let c = [accent.red(), accent.green(), accent.blue()].map(|c| (mix(c, t) * a).round() as u32);
        *p = (*p & 0xff00_0000) | c[0] << 16 | c[1] << 8 | c[2];
    }
    stamp(&mut map, &inks);
    Some(map)
}

/// Pionowa karta 4:5 w schowku: `data` z listening_recap, `title` nagłówek widoku. `done` woła się po toaście.
pub fn copy_recap(data: &Value, title: &str, done: impl FnOnce() + Send + 'static) {
    let a = crate::appearance::tokens().accent_base;
    let accent = Color::from_rgba(a.r, a.g, a.b, 1.0).unwrap_or(Color::WHITE);
    let inks = recap_text(data, title, a.to_slint());
    zp::rt::spawn_blocking(move || {
        let ok = inks.ok().and_then(|i| recap_card(i, accent)).is_some_and(to_clipboard);
        let _ = slint::invoke_from_event_loop(move || {
            match ok {
                true => toast::push(&tr("recapCardCopied"), Tone::Success),
                false => toast::push(&tr("recapCardFailed"), Tone::Error),
            }
            done();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // 10 px na znak wystarcza, żeby sprawdzić łamanie bez prawdziwej czcionki
    fn ten(t: &str) -> f32 {
        t.chars().count() as f32 * 10.0
    }

    #[test]
    fn text_wraps_and_ends_with_an_ellipsis_like_the_web_card() {
        assert_eq!(wrap(&ten, "Krótki tytuł", 300.0, 2), ["Krótki tytuł"]);
        assert_eq!(wrap(&ten, "aaaa bbbb cccc dddd eeee ffff", 100.0, 2), ["aaaa bbbb", "cccc dddd…"]);
        assert_eq!(fit_line(&ten, &"ż".repeat(30), 100.0), format!("{}…", "ż".repeat(9)));
        assert_eq!(wrap(&ten, "", 100.0, 2), [""]);
    }

    #[test]
    fn the_wave_matches_the_web_and_loops() {
        // wartości z waveLevels('abcdefghijk', 0.3) w przeglądarce
        let l = levels("abcdefghijk", 0.3);
        for (i, web) in [(0, 0.806_515_289_633_793_2), (1, 0.206_417_134_449_982_97), (59, 0.541_841_519_214_149)] {
            assert!((l[i] - web).abs() < 1e-9, "{i}: {}", l[i]);
        }
        let (a, b) = (levels("abcdefghijk", 0.0), levels("abcdefghijk", 1.0));
        assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-6));
        assert!(a.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn the_card_has_the_cover_in_the_middle_and_the_text_on_top() {
        let red = RgbImage::from_pixel(160, 90, image::Rgb([200, 10, 10]));
        let dot = Ink { tile: Tile { px: vec![0xffff_ffff], w: 1, h: 1 }, x: 5, y: 5 };
        let map = base(270, 0.0, Some(&red), false, &[dot]).unwrap();
        let at = |x: u32, y: u32| map.pixel(x, y).map(|p| (p.red(), p.green(), p.blue())).unwrap();
        // tło pod okładką prześwituje przez jej wygładzone krawędzie, a środek ma czysty kolor
        assert_eq!(at(135, 95), (200, 10, 10));
        assert_eq!(at(5, 5), (255, 255, 255));
        assert!(at(20, 95).0 < 80, "poświata gaśnie przy brzegu: {:?}", at(20, 95));
        assert!(base(270, 20.0, None, true, &[]).unwrap().pixel(0, 0).unwrap().alpha() < 30, "zaokrąglony podgląd");
    }

    #[test]
    fn the_hero_number_fades_from_the_accent_to_white() {
        let row = |w: i32| Ink { tile: Tile { px: vec![0xffff_ffff; w as usize], w, h: 1 }, x: 80, y: 300 };
        let map = recap_card(vec![row(1), row(1), row(920)], Color::from_rgba8(0, 0, 255, 255)).unwrap();
        let red = |x: u32| map.pixel(x, 300).unwrap().red();
        assert_eq!((map.width(), map.height()), (1080, 1350));
        assert!(red(81) < 5 && red(540) > 100 && red(540) < 150 && red(998) > 250);
    }
}
