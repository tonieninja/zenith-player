// Tekst zsynchronizowany niezależnie od tego, kto go pokazuje: stany, układ i kafelki wierszy rysowane przez Slinta.
// Ruch wierszy tekstu. Ruszają nimi `lyrics` (kompozytor Windows) i `softrail` (Linux i macOS).
use crate::blur;
use crate::karaoke::{self, Timing};
use crate::layers::motion::Anim;
use crate::lyricsview::Verse;
use crate::paint::{compose, Painter, Tile, OUTFIT_LH};
use i_slint_core::textlayout::sharedparley::{zenith_probe_arm, zenith_probe_take, ZenithProbe};
use std::time::{Duration, Instant};

/// Przejście wierszy; sprężyna robi 90% drogi w 0,4 tego czasu.
pub const SLIDE_SECS: f64 = 0.9;
/// Przewijanie kółkiem: krótki dojazd, nie tempo przejścia wierszy.
pub const WHEEL_SECS: f64 = 0.32;
// tyle lista stoi tam, dokąd dojechało kółko, zanim wróci do bieżącego wiersza
const AWAY_SECS: f64 = 3.0;
/// Wiersz pod mijanym rusza o tyle później niż poprzedni, najdalej `WAVE_ROWS` razy.
const WAVE_SECS: f64 = 0.035;
const WAVE_ROWS: usize = 8;
/// Poświata jest miękka, więc wystarcza jej ćwiartka rozdzielczości powiększana przez kompozytor.
pub const GLOW_SHRINK: usize = 4;
/// Rozjazd zegara piosenki i animacji, od którego wypełnienie rusza od nowa (60 ms).
const DRIFT_SECS: f64 = 0.06;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Past,
    Upcoming,
    Next,
    Active,
}

impl State {
    /// Przed pierwszym wierszem (idx None) wszystkie czekają i żaden nie jest „następny”.
    pub fn of(i: usize, idx: Option<usize>) -> Self {
        match idx {
            Some(a) if i == a => State::Active,
            Some(a) if i == a + 1 => State::Next,
            Some(a) if i < a => State::Past,
            _ => State::Upcoming,
        }
    }

    /// Jedna grubość we wszystkich stanach: inna zmienia szerokość i łamanie, więc przenikanie pokazywałoby dwa teksty.
    pub fn look(self, boost: f32) -> Look {
        match self {
            State::Past => Look {
                opacity: 0.15 + boost * 0.4,
                dy: -3.0,
                scale: 0.94,
                weight: 720,
                size: 0.9,
            },
            State::Upcoming => Look {
                opacity: 0.14 + boost * 0.4,
                dy: 5.0,
                scale: 0.95,
                weight: 720,
                size: 1.0,
            },
            // następny wiersz: 3 px wiersza i −1 px samego tekstu
            State::Next => Look {
                opacity: 0.46,
                dy: 2.0,
                scale: 0.985,
                weight: 720,
                size: 1.0,
            },
            State::Active => Look {
                opacity: 1.0,
                dy: 0.0,
                scale: 1.04,
                weight: 720,
                size: 1.0,
            },
        }
    }
}

/// Część wiersza: tekst, latynizacja, tłumaczenie, chórki.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Main,
    Roman,
    Trans,
    Bg,
}

impl Part {
    /// (rozmiar w em wiersza, grubość albo 0 dla grubości wiersza, letter-spacing w em, kursywa, krycie)
    fn look(self) -> (f32, i32, f32, bool, f32) {
        match self {
            Part::Main => (1.0, 0, -0.018, false, 1.0),
            Part::Roman => (0.72, 640, -0.005, true, 1.0),
            Part::Trans => (0.72, 520, -0.005, false, 0.58),
            Part::Bg => (0.72, 560, -0.005, false, 0.7),
        }
    }

    /// Latynizacja wypełnia się jak tekst, tłumaczenie stoi, a chórki mają własne czasy.
    fn sings(self) -> bool {
        matches!(self, Part::Main | Part::Roman)
    }
}

fn parts(v: &Verse) -> impl Iterator<Item = (Part, &str)> {
    [
        (Part::Main, Some(v.text.as_str())),
        (Part::Roman, v.roman.as_deref()),
        (Part::Trans, v.trans.as_deref()),
        (Part::Bg, v.bg.as_deref()),
    ]
    .into_iter()
    .filter_map(|(p, t)| Some((p, t?)))
}

pub struct Look {
    pub opacity: f32,
    pub dy: f32,
    pub scale: f32,
    pub weight: i32,
    pub size: f32,
}

#[derive(Clone, Debug)]
pub struct Style {
    /// krój z ustawień, skórki albo pisma piosenki
    pub family: slint::SharedString,
    /// --font-size w px logicznych
    pub font: f32,
    /// --text-boost
    pub boost: f32,
    /// --text-strong, kolor liter
    pub text: [u8; 3],
    /// --ink 0..1, kolor poświat
    pub ink: [f32; 3],
    /// --accent-glow: kolor i krycie zewnętrznej poświaty aktywnego wiersza
    pub glow: [f32; 4],
    /// --shade: siła ciemnych cieni pod tekstem
    pub shade: f32,
    /// wypełnianie aktywnego wiersza (wyłączone w lekkim trybie tekstu)
    pub karaoke: bool,
    /// wiersze rozmyte tym mocniej, im dalej od aktywnego
    pub haze: bool,
    /// poświaty ::before i ::after (skórka pixel je chowa)
    pub glows: bool,
    /// stałe krycie nieaktywnych wierszy (skórka contrast: .75), None to krycie szyny
    pub dim: Option<f32>,
}

/// Pozycja piosenki (z przesunięciem tekstu) w chwili `at` i tempo, 0 w pauzie.
#[derive(Clone, Copy)]
pub struct Clock {
    pos: f64,
    at: Instant,
    pub rate: f64,
}

impl Clock {
    pub fn now(&self) -> f64 {
        self.pos + self.at.elapsed().as_secs_f64() * self.rate
    }
}

/// Wiersz ekranu i jego klatki wypełniania.
pub type Sweep = (karaoke::Row, Vec<(f64, f32)>);

/// Wypełniana część wiersza: litery w --text-strong, jej y względem tekstu wiersza, geometria z sondy i bajty słów.
pub struct Fill {
    pub tile: Tile,
    pub y: f32,
    probe: ZenithProbe,
    refs: Vec<Option<usize>>,
    /// czasy słów tej części, chórki śpiewają obok głównego głosu
    words: Vec<(f64, usize)>,
}

pub struct Drawn {
    /// zapas nad tekstem na kanę pierwszego wiersza, px fizyczne
    pub top: i32,
    pub face: Tile,
    /// litery tekstu i latynizacji w --text-strong bez tłumaczenia i chórków, źródło poświat; None = face
    lit: Option<Tile>,
    pub fills: Vec<Fill>,
}

impl Drawn {
    pub fn lit(&self) -> &Tile {
        self.lit.as_ref().unwrap_or(&self.face)
    }
}

/// Kafelek rozmyty gaussem `sigma` px i pomniejszony `f` razy, z marginesem na rozmycie z każdej strony.
pub fn hazy(t: &Tile, sigma: f32, f: usize) -> (Tile, f32) {
    // średnia z bloku i dwuliniowe powiększenie same rozmywają o tyle (wariancja w px²)
    let own = if f > 1 { (3 * f * f - 1) as f32 / 12.0 } else { 0.0 };
    let sigma = (sigma * sigma - own).max(0.0).sqrt() / f as f32;
    let pad = (3.0 * sigma).ceil() as usize + (f > 1) as usize;
    let (tw, w, h) = (t.w as usize, (t.w as usize).div_ceil(f) + 2 * pad, (t.h as usize).div_ceil(f) + 2 * pad);
    let part = 1.0 / (f * f) as f32;
    let mut px = vec![0u32; w * h];
    // białe litery mają wszystkie kanały równe, więc liczy się tylko jeden
    let white = t.px.iter().all(|p| p.rotate_left(8) == *p);
    for shift in if white { &[0][..] } else { &[0, 8, 16, 24] } {
        let mut ch = vec![0f32; w * h];
        for (to, rows) in ch.chunks_exact_mut(w).skip(pad).zip(t.px.chunks((tw * f).max(1))) {
            for row in rows.chunks_exact(tw) {
                let blocks = to[pad..].iter_mut().zip(row.chunks(f));
                blocks.for_each(|(o, b)| *o += b.iter().map(|p| (p >> shift & 255) as f32).sum::<f32>() * part);
            }
        }
        let soft = crate::blur::gauss(&ch, w, h, sigma);
        px.iter_mut().zip(&soft).for_each(|(o, v)| *o |= ((v.clamp(0.0, 255.0) + 0.5) as u32) << shift);
    }
    if white {
        px.iter_mut().for_each(|p| *p *= 0x0101_0101);
    }
    (Tile { px, w: w as i32, h: h as i32 }, (pad * f) as f32)
}

/// Fala idzie w stronę ruchu: aktywny i to, co już minęło, rusza od razu, a reszta jedzie za nimi.
pub fn wave_wait(i: usize, active: Option<usize>, down: bool) -> f64 {
    let a = active.unwrap_or(0);
    let behind = if down { i.saturating_sub(a) } else { a.saturating_sub(i) };
    behind.min(WAVE_ROWS) as f64 * WAVE_SECS
}

/// Miejsce punktu `t` wiersza o wysokości `h` po przeskalowaniu wokół środka.
pub fn scaled(h: f32, scale: f32, t: f32) -> f32 {
    h / 2.0 + scale * (t - h / 2.0)
}

pub struct Row<S> {
    pub text: Verse,
    pub state: State,
    /// wysokość w px fizycznych dla obecnego stanu
    pub h: f32,
    pub y: f32,
    /// to, co stoi na ekranie; None poza zasięgiem przewijania
    pub shown: Option<S>,
    pub timing: Option<Timing>,
}

pub struct Sheet<S> {
    paint: Painter,
    pub scale: f32,
    pub style: Style,
    /// powiększenie stanu od razu w literach, gdy nikt nie skaluje gotowego kafelka
    pub baked: bool,
    pub w: f32,
    pub h: f32,
    pub scroll: Anim,
    /// ostatni ruch kółkiem
    pub away: Option<Instant>,
    pub rows: Vec<Row<S>>,
    // pierwszy wiersz bez policzonej wysokości
    todo: usize,
    pub idx: Option<usize>,
    pub hover: Option<usize>,
    pub clock: Clock,
}

impl<S> Sheet<S> {
    /// Szyna `w`×`h` px fizycznych; `scale` to skala ekranu.
    pub fn new(w: f32, h: f32, scale: f32, style: Style, baked: bool) -> Result<Self, String> {
        let paint = Painter::new(scale)?;
        paint.tile.set_family(style.family.clone());
        Ok(Sheet {
            paint,
            scale,
            style,
            baked,
            w,
            h,
            scroll: Anim::still(0.0),
            away: None,
            rows: Vec::new(),
            todo: 0,
            idx: None,
            hover: None,
            clock: Clock { pos: 0.0, at: Instant::now(), rate: 0.0 },
        })
    }

    /// Wiersze z czasami wypełniania (puste: aktywny świeci od razu cały), od razu ustawione na `idx`.
    pub fn fill(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) {
        self.lay(lines, timing, idx);
        self.measure_next(Duration::MAX);
    }

    /// Jak `fill`, ale wysokości i miejsca wierszy liczy dopiero `measure_next`.
    pub fn lay(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) {
        let mut timing = timing.into_iter();
        self.idx = idx;
        self.rows = lines
            .into_iter()
            .enumerate()
            .map(|(i, text)| Row {
                h: 0.0,
                y: 0.0,
                state: State::of(i, idx),
                text,
                shown: None,
                timing: timing.next(),
            })
            .collect();
        self.todo = 0;
        self.hover = None;
        self.scroll = Anim::still(0.0);
    }

    /// Wszystkie wiersze mają już swoje miejsca.
    pub fn measured(&self) -> bool {
        self.todo >= self.rows.len()
    }

    /// Wysokości kolejnych wierszy przez najwyżej `most`: 80 wierszy naraz zatrzymywało okno na kilka ms.
    pub fn measure_next(&mut self, most: Duration) {
        let from = Instant::now();
        while !self.measured() {
            let i = self.todo;
            self.rows[i].h = self.measure(&self.rows[i].text, self.rows[i].state);
            self.todo += 1;
            if from.elapsed() >= most {
                break;
            }
        }
        if self.measured() {
            self.layout();
            self.scroll = Anim::still(-self.target());
        }
    }

    /// Nowy bieżący wiersz: lista staje od razu w nowym miejscu, a zwrócony przeskok w px wiersze nadrabiają same.
    pub fn activate(&mut self, idx: Option<usize>) -> f32 {
        self.idx = idx;
        for i in 0..self.rows.len() {
            let s = State::of(i, idx);
            if s != self.rows[i].state {
                self.rows[i].state = s;
                self.rows[i].h = self.measure(&self.rows[i].text, s);
            }
        }
        self.layout();
        let away = self.away.is_some_and(|t| t.elapsed().as_secs_f64() < AWAY_SECS);
        let to = if away { self.wheel_to(0.0) } else { self.target() };
        // daleki skok pokazuje tylko ostatni ekran drogi, bez rysowania setek mijanych wierszy
        let shift = (to + self.scroll.now()).clamp(-self.h, self.h);
        self.scroll = Anim::still(-to);
        shift
    }

    /// Cel przewinięcia o `dy` px w granicach listy.
    pub fn wheel_to(&self, dy: f32) -> f32 {
        (-self.scroll.to() + dy).clamp(0.0, self.end())
    }

    /// Wiersze w zasięgu przewijania od `from` (± ćwierć ekranu).
    pub fn reach(&self, from: f32) -> Vec<usize> {
        let to = -self.scroll.to();
        let lo = from.min(to) - self.h / 4.0;
        let hi = from.max(to) + self.h * 1.25;
        let near = |r: &Row<S>| r.y + r.h >= lo && r.y <= hi;
        (0..self.rows.len()).filter(|&i| near(&self.rows[i])).collect()
    }

    /// Jak `reach`, a reszta zwalnia to, co miała na ekranie.
    pub fn near(&mut self, from: f32) -> Vec<usize> {
        let near = self.reach(from);
        for (i, r) in self.rows.iter_mut().enumerate() {
            if near.binary_search(&i).is_err() {
                r.shown = None;
            }
        }
        near
    }

    /// Wiersz `i` widać w którejś chwili przewijania od `from`, choćby samą poświatą.
    pub fn seen(&self, i: usize, from: f32) -> bool {
        let (r, to) = (&self.rows[i], -self.scroll.to());
        r.y + 2.0 * r.h >= from.min(to) && r.y - r.h <= from.max(to) + self.h
    }

    /// Nowy zegar piosenki; false, gdy stary zgadza się z nim i wypełnienie może jechać dalej.
    pub fn retime(&mut self, pos: f64, rate: f64) -> bool {
        if self.clock.rate == rate && (self.clock.now() - pos).abs() <= DRIFT_SECS {
            return false;
        }
        self.clock = Clock { pos, at: Instant::now(), rate };
        true
    }

    /// Warstwy poświaty wiersza: miękka następnego albo pełna aktywnego.
    pub fn halo(&self, soft: bool) -> Vec<(f32, [f32; 4])> {
        let [ir, ig, ib] = self.style.ink;
        match soft {
            _ if !self.style.glows => Vec::new(),
            true => vec![(9.0, [ir, ig, ib, 0.1])],
            false => vec![(24.0, self.style.glow), (12.0, [ir, ig, ib, 0.22])],
        }
    }

    /// Miękka krawędź wypełnienia 0,9 em w px fizycznych, najmniej 8 px.
    pub fn feather(&self) -> f32 {
        (self.style.font * 0.9).round().max(8.0) * self.scale
    }

    /// Czas wypełniania całego wiersza w s, wspólny dla głównego głosu i chórków.
    pub fn span(&self, timing: &Timing, fills: &[Fill]) -> f64 {
        let each = fills.iter().map(|f| karaoke::span(timing.start, timing.end, &f.words));
        each.fold(0.0, f64::max)
    }

    /// Wypełnianie części `f`: wiersze ekranu z klatkami na odcinku `span` s.
    pub fn sweep(&self, timing: &Timing, f: &Fill, span: f64) -> Vec<Sweep> {
        let (rows, mut marks) = self.marks(timing, f);
        // część krótsza niż cały wiersz stoi wypełniona do końca
        if let Some(&(_, end)) = marks.last().filter(|m| m.0 < span) {
            marks.push((span, end));
        }
        let frames = |r: karaoke::Row| (r, karaoke::row_frames(&marks, span, r.at, r.w));
        rows.into_iter().map(frames).collect()
    }

    /// Długie sylaby wiersza ekranu `row`; jeden odcinek (dwa znaczniki) to cały wiersz, a nie sylaba.
    pub fn swells(&self, timing: &Timing, f: &Fill, row: &karaoke::Row) -> Vec<karaoke::Swell> {
        if f.words.len() < 3 {
            return Vec::new();
        }
        karaoke::swells(&self.marks(timing, f).1, row, self.style.font * 5.0 * self.scale)
    }

    fn marks(&self, timing: &Timing, f: &Fill) -> (Vec<karaoke::Row>, Vec<karaoke::Mark>) {
        // pad 0,6 em, najmniej 8 px
        let pad = (self.style.font * 0.6).round().max(8.0) * self.scale;
        let span = karaoke::span(timing.start, timing.end, &f.words);
        let rows = karaoke::rows(&f.probe.lines, f.tile.w as f32, f.tile.h as f32, pad);
        let end = karaoke::rows_end(&rows);
        let mut marks = vec![(0.0, 0.0)];
        for (&(t, chars), r) in f.words.iter().zip(&f.refs) {
            let px = match r.and_then(|k| f.probe.carets.get(k)) {
                _ if chars < 1 => 0.0,
                Some(&(line, x)) => karaoke::axis_px(&rows, line, x),
                None => end,
            };
            marks.push((t.min(span), px));
        }
        marks.push((span, end));
        (rows, marks)
    }

    /// Powiększenie wpisane w litery.
    pub fn zoom(&self, look: &Look) -> f32 {
        if self.baked { look.scale } else { 1.0 }
    }

    /// Szerokość tekstu w px logicznych: wiersz ma padding 4 px z lewej i 6% z prawej.
    fn text_width(&self) -> f32 {
        (self.w / self.scale) * 0.94 - 4.0
    }

    /// Wiersz dosunięty do prawej: drugi głos, a w oknie od prawej pierwszy.
    pub fn right(&self, i: usize) -> bool {
        // w oknie od prawej Slint odbija to, co rysuje sam, a warstwy Windows trzeba odbić tutaj
        self.flips(&self.rows[i].text)
    }

    fn flips(&self, v: &Verse) -> bool {
        v.right != (!self.baked && i_slint_core::mirrored())
    }

    /// Lewa krawędź tekstu w px fizycznych: drugi głos w duecie ma padding 6% z lewej i 4 px z prawej.
    pub fn text_x(&self, i: usize) -> f32 {
        match self.right(i) {
            true => self.w * 0.06,
            false => 4.0 * self.scale,
        }
    }

    /// Odstęp 0,1 em między częściami stosu w px fizycznych.
    fn gap(&self, look: &Look) -> i32 {
        (self.style.font * look.size * 0.1 * self.scale).round() as i32
    }

    fn setup_tile(&self, text: &str, look: &Look, part: Part, v: &Verse) {
        let (size, weight, tracking, italic, alpha) = part.look();
        let t = &self.paint.tile;
        t.set_text(text.into());
        t.set_font_size(self.style.font * look.size * size * self.zoom(look));
        t.set_weight(if weight == 0 { look.weight } else { weight });
        t.set_tracking(tracking);
        t.set_italic(italic);
        t.set_right(v.right);
        let lh = match part == Part::Main && v.ruby.is_some() {
            true => 1.7,
            false => 1.38,
        };
        t.set_lhf(lh / OUTFIT_LH);
        // mniejszy wiersz łamie się tam, gdzie pełny; dosunięty do prawej zostaje szeroki, bo trzyma go prawa krawędź
        let fit = if self.flips(v) { 1.0 } else { look.size };
        t.set_wrap_width(self.text_width() * self.zoom(look) * fit);
        let [r, g, b] = self.style.text;
        let a = (alpha * 255.0).round() as u8;
        t.set_ink(slint::Color::from_argb_u8(a, r, g, b));
    }

    /// Wysokość wiersza w px fizycznych: min-height 1.55 em i padding 11 px u góry i u dołu.
    fn measure(&self, v: &Verse, state: State) -> f32 {
        let look = state.look(self.style.boost);
        let mut h = 0.0;
        for (k, (part, text)) in parts(v).enumerate() {
            self.setup_tile(text, &look, part, v);
            let gap = if k > 0 { self.gap(&look) as f32 } else { 0.0 };
            h += self.paint.tile.get_text_height() / self.zoom(&look) * self.scale + gap;
        }
        (self.style.font * 1.55 * self.scale).max(h + 22.0 * self.scale)
    }

    /// Kafelek części; `ink` (RGBA 0–1) zamiast --text-strong, np. nieśpiewana część aktywnego wiersza.
    /// Z `probe` zwraca też geometrię tych bajtów, a tekst z kaną ma nad sobą zapas (ostatnia wartość, px).
    fn render_part(
        &self,
        v: &Verse,
        part: Part,
        text: &str,
        state: State,
        ink: Option<[f32; 4]>,
        probe: Option<Vec<usize>>,
    ) -> (Tile, Option<ZenithProbe>, i32) {
        if part == Part::Main && v.ruby.is_some() {
            let (tile, geo, pad) =
                self.render_ruby(v, state, ink, probe.clone().unwrap_or_default());
            return (tile, probe.map(|_| geo), pad);
        }
        let armed = probe.is_some();
        if let Some(o) = probe {
            zenith_probe_arm(o);
        }
        let tile = self.render_as(text, part, state, v, ink);
        (
            tile,
            armed.then(|| zenith_probe_take().unwrap_or_default()),
            0,
        )
    }

    fn render_as(
        &self,
        text: &str,
        part: Part,
        state: State,
        v: &Verse,
        ink: Option<[f32; 4]>,
    ) -> Tile {
        let look = state.look(self.style.boost);
        self.setup_tile(text, &look, part, v);
        if let Some([r, g, b, a]) = ink {
            self.paint
                .tile
                .set_ink(slint::Color::from_argb_f32(a, r, g, b));
        }
        self.paint
            .snapshot(self.text_width() * self.zoom(&look), self.paint.tile.get_text_height())
    }

    /// Tekst wiersza z kaną nad kanji; interlinia 1.7.
    fn render_ruby(
        &self,
        v: &Verse,
        state: State,
        ink: Option<[f32; 4]>,
        words: Vec<usize>,
    ) -> (Tile, ZenithProbe, i32) {
        let em = self.style.font * state.look(self.style.boost).size;
        let [r, g, b] = self.style.text;
        let color = match ink {
            Some([r, g, b, a]) => slint::Color::from_argb_f32(a, r, g, b),
            None => slint::Color::from_rgb_u8(r, g, b),
        };
        let pieces = v.ruby.as_deref().unwrap_or_default();
        self.paint.ruby(pieces, words, em, color, 1.7, || {
            self.render_as(&v.text, Part::Main, state, v, ink)
        })
    }

    /// Cały stos wiersza. Przy wypełnianiu tekst i latynizacja mają kolor nieśpiewanej części
    /// (niewypełnione słowa mają krycie 0,62), a ich litery w pełnym kolorze i geometria idą do `fills`.
    pub fn draw(&self, i: usize, state: State, wipe: bool) -> Drawn {
        let v = &self.rows[i].text;
        let look = state.look(self.style.boost);
        let words = self.rows[i]
            .timing
            .as_ref()
            .map_or(&[][..], |t| &t.words[..]);
        let sung = v.text.encode_utf16().count().max(1) as f64;
        let [r, g, b] = self.style.ink;
        let base_ink = [r, g, b, unsung(self.style.boost, self.style.haze)];
        let mut faces: Vec<(Part, Tile, i32, Option<usize>)> = Vec::new();
        let mut fills = Vec::new();
        let (mut y, mut top) = (0, 0);
        for (part, text) in parts(v) {
            if !faces.is_empty() {
                y += self.gap(&look);
            }
            let backing = part == Part::Bg && !v.bg_words.is_empty();
            let filled = wipe && (part.sings() || backing) && !karaoke::rtl_first(text);
            let face = if filled {
                // zapis łaciński jest dłuższy od oryginału, a czas słów ten sam
                let (ratio, words) = match backing {
                    true => (1.0, &v.bg_words[..]),
                    false => (text.encode_utf16().count() as f64 / sung, words),
                };
                let marks: Vec<(f64, usize)> = words
                    .iter()
                    .map(|&(t, c)| (t, (c as f64 * ratio).round() as usize))
                    .collect();
                let (offsets, refs) = karaoke::probe_offsets(text, &marks);
                let (face, _, pad) = self.render_part(v, part, text, state, Some(base_ink), None);
                let (tile, probe, _) = self.render_part(v, part, text, state, None, Some(offsets));
                top = top.max(pad);
                fills.push(Fill {
                    tile,
                    y: y as f32,
                    probe: probe.unwrap_or_default(),
                    refs,
                    words: marks,
                });
                face
            } else {
                let (face, _, pad) = self.render_part(v, part, text, state, None, None);
                top = top.max(pad);
                face
            };
            let h = face.h;
            faces.push((part, face, y, filled.then(|| fills.len() - 1)));
            y += h;
        }
        for f in &mut fills {
            f.y -= top as f32;
        }
        let w = faces.iter().map(|f| f.1.w).max().unwrap_or(1);
        // wiersz z kaną nie ma poświaty (latynizacja nadal ma)
        let glows = |p: Part| p.sings() && !(p == Part::Main && v.ruby.is_some());
        let lit = (faces.len() > 1 || !fills.is_empty() || v.ruby.is_some()).then(|| {
            let strong: Vec<(&Tile, i32)> = faces
                .iter()
                .filter(|f| glows(f.0))
                .map(|(_, t, y, k)| (k.map_or(t, |k| &fills[k].tile), *y))
                .collect();
            compose(&strong, w, y)
        });
        let face = match faces.len() {
            1 => faces.pop().expect("jedna część").1,
            _ => {
                let all: Vec<(&Tile, i32)> = faces.iter().map(|(_, t, y, _)| (t, *y)).collect();
                compose(&all, w, y)
            }
        };
        Drawn {
            face,
            lit,
            fills,
            top,
        }
    }

    /// O ile px poświata wystaje poza litery.
    pub fn glow_pad(&self, layers: &[(f32, [f32; 4])]) -> f32 {
        let sigma = layers.iter().map(|l| l.0).fold(0.0, f32::max) * self.scale / GLOW_SHRINK as f32;
        (sigma * 3.0).ceil() * GLOW_SHRINK as f32
    }

    /// Poświata z maski liter: warstwy od dołu do góry, każda (σ w px logicznych, kolor RGBA).
    pub fn glow(&self, tile: &Tile, layers: &[(f32, [f32; 4])]) -> (Tile, f32) {
        let alpha: Vec<u8> = tile.px.iter().map(|p| (p >> 24) as u8).collect();
        let pad = self.glow_pad(layers) as usize / GLOW_SHRINK;
        let (mask, w, h) =
            blur::shrink_alpha(&alpha, tile.w as usize, tile.h as usize, GLOW_SHRINK, pad);
        let mut acc = vec![[0.0f32; 4]; w * h];
        for &(sigma, [r, g, b, a]) in layers {
            let blurred = blur::gauss(&mask, w, h, sigma * self.scale / GLOW_SHRINK as f32);
            for (dst, m) in acc.iter_mut().zip(blurred) {
                let sa = (m * a).min(1.0);
                let keep = 1.0 - sa;
                *dst = [
                    r * sa + dst[0] * keep,
                    g * sa + dst[1] * keep,
                    b * sa + dst[2] * keep,
                    sa + dst[3] * keep,
                ];
            }
        }
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let px = acc
            .iter()
            .map(|c| q(c[3]) << 24 | q(c[0]) << 16 | q(c[1]) << 8 | q(c[2]))
            .collect();
        (
            Tile {
                px,
                w: w as i32,
                h: h as i32,
            },
            (pad * GLOW_SHRINK) as f32,
        )
    }

    fn layout(&mut self) {
        let mut y = 0.0;
        for r in &mut self.rows {
            r.y = y;
            y += r.h;
        }
    }

    /// Wysokość listy z miejscem pod ostatnim wierszem i docelowe przewinięcie w px fizycznych, dla paska przewijania.
    pub fn extent(&self) -> (f32, f32) {
        (self.h + self.end(), -self.scroll.to())
    }

    /// Wiersz pod punktem `y` (px fizyczne od górnej krawędzi szyny) przy docelowym przewinięciu.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        let y = y - self.scroll.to();
        self.rows.iter().position(|r| y >= r.y && y < r.y + r.h)
    }

    /// Pozycja przewinięcia, przy której wiersz stoi na środku, w granicach listy.
    fn target(&self) -> f32 {
        let Some(r) = self.idx.and_then(|i| self.rows.get(i)) else {
            return 0.0;
        };
        (r.y - (self.h - r.h) / 2.0).clamp(0.0, self.end())
    }

    /// Najdalsze przewinięcie: ostatni wiersz też staje na środku, a lista mieszcząca się w całości stoi.
    fn end(&self) -> f32 {
        self.rows.last().map_or(0.0, |l| last_stop(l.y, l.h, self.h))
    }

    /// Krycie wiersza: pod myszą jaśniejszy, aktywny bez zmian.
    pub fn opacity(&self, i: usize, state: State) -> f32 {
        let base = match (self.style.dim.filter(|_| state != State::Active), self.hover == Some(i), state) {
            (Some(d), ..) => d,
            (_, true, State::Past | State::Upcoming) => 0.36,
            (_, true, State::Next) => 0.5,
            _ => state.look(self.style.boost).opacity,
        };
        match state {
            State::Past | State::Upcoming => {
                let r = &self.rows[i];
                // rozmyte litery sięgają o 2σ dalej, więc ucięcie widać wcześniej
                let pad = 11.0 * self.scale - 2.0 * self.haze(i);
                base * edge(r.y + self.scroll.to(), r.h, self.h, pad, 0.2 * self.style.font * self.scale)
            }
            _ => base,
        }
    }

    /// Rozmycie wiersza (σ w px fizycznych); pod myszą cały tekst jest ostry, bo ktoś go czyta albo klika.
    pub fn haze(&self, i: usize) -> f32 {
        let Some(a) = self.idx.filter(|_| self.style.haze && self.hover.is_none()) else { return 0.0 };
        // em: przy literach 45 px to 0,7, 1,9, 3 i 4 px
        [0.0, 0.016, 0.042, 0.066, 0.088][i.abs_diff(a).min(4)] * self.style.font * self.scale
    }

    /// Wiersz wypełnia się, gdy są czasy, tryb tekstu nie jest lekki i któraś śpiewana część idzie od lewej.
    pub fn wipes(&self, i: usize) -> bool {
        let row = &self.rows[i];
        self.style.karaoke
            && row.timing.is_some()
            && parts(&row.text).any(|(p, t)| p.sings() && !karaoke::rtl_first(t))
    }

    /// Litery wypełnienia z cieniem 0 1px 2px rgb(0 0 0 / 0.7·shade) liczonym w pełnej rozdzielczości.
    pub fn shadowed(&self, t: &Tile) -> Tile {
        let (w, h) = (t.w as usize, t.h as usize);
        let alpha: Vec<f32> = t.px.iter().map(|p| (p >> 24) as f32 / 255.0).collect();
        let blurred = blur::gauss(&alpha, w, h, self.scale);
        let dy = self.scale.round() as usize;
        let strength = 0.7 * self.style.shade;
        // cień o `dy` wierszy niżej niż litery
        let above = std::iter::repeat_n(0.0, dy * w).chain(blurred);
        let px =
            t.px.iter()
                .zip(above)
                .map(|(&p, m)| {
                    let ta = (p >> 24) as f32 / 255.0;
                    let a = ta + (m * strength).min(1.0) * (1.0 - ta);
                    // kolory są przemnożone przez alfę, a czarny cień nic do nich nie dodaje
                    ((a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 24 | (p & 0x00ff_ffff)
                })
                .collect();
        Tile { px, w: t.w, h: t.h }
    }
}

/// Wiersz wystający poza szynę gaśnie, zanim jej brzeg utnie `most` px liter; `pad` to odstęp nad nimi i pod nimi.
fn edge(y: f32, h: f32, view: f32, pad: f32, most: f32) -> f32 {
    let cut = h.min(view) - ((y + h).min(view) - y.max(0.0));
    (1.0 - (cut - pad) / most).clamp(0.0, 1.0)
}

fn last_stop(y: f32, h: f32, view: f32) -> f32 {
    if y + h > view { y + (h - view) / 2.0 } else { 0.0 }
}

/// Krycie słów, których jeszcze nie zaśpiewano; przy pełnym nie byłoby widać wypełniania.
fn unsung(boost: f32, stage: bool) -> f32 {
    // na scenie boost rozjaśnia tylko czekające wiersze
    0.62 + if stage { 0.0 } else { boost.min(0.2) }
}

/// Grubość i rozmiar liter: ich zmiana to nowy kafelek.
pub fn face_look(s: State, boost: f32) -> (i32, f32) {
    let l = s.look(boost);
    (l.weight, l.size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blurred_tile_keeps_its_ink_and_grows_by_the_margin() {
        let dot = Tile { px: vec![0xffff_ffff; 400], w: 20, h: 20 };
        let (t, pad) = hazy(&dot, 2.0, 1);
        assert_eq!((t.w, t.h, pad), (32, 32, 6.0));
        let ink: u32 = t.px.iter().map(|p| p >> 24).sum();
        assert!((ink as f32 / (400.0 * 255.0) - 1.0).abs() < 0.03, "{ink}");
    }

    #[test]
    fn a_blur_drawn_at_half_size_looks_like_the_full_one() {
        // litera „L” o nieparzystych bokach, więc ostatni blok jest niepełny
        let (w, h) = (41, 35);
        let on = |x: i32, y: i32| (4..11).contains(&x) && y > 3 || (4..37).contains(&x) && (25..32).contains(&y);
        let px = (0..w * h).map(|i| if on(i % w, i / w) { 0xffff_ffff } else { 0 }).collect();
        let letter = Tile { px, w, h };
        for sigma in [2.5, 3.0, 5.3] {
            let ((big, a), (small, b)) = (hazy(&letter, sigma, 1), hazy(&letter, sigma, 2));
            let at = |t: &Tile, x: i32, y: i32| {
                let inside = (0..t.w).contains(&x) && (0..t.h).contains(&y);
                if inside { (t.px[(y * t.w + x) as usize] >> 24) as f32 } else { 0.0 }
            };
            let grown = |x: i32, y: i32| {
                let (u, v) = ((x as f32 + b + 0.5) / 2.0 - 0.5, (y as f32 + b + 0.5) / 2.0 - 0.5);
                let (i, j, s, t) = (u.floor() as i32, v.floor() as i32, u - u.floor(), v - v.floor());
                let row = |j| at(&small, i, j) * (1.0 - s) + at(&small, i + 1, j) * s;
                row(j) * (1.0 - t) + row(j + 1) * t
            };
            let spots = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
            let worst = spots.map(|(x, y)| (at(&big, x + a as i32, y + a as i32) - grown(x, y)).abs()).fold(0.0, f32::max);
            assert!(worst < 10.0, "σ {sigma}: {worst}");
        }
    }

    #[test]
    fn rows_leave_one_by_one_behind_the_active_one() {
        let wait = |i, down| (wave_wait(i, Some(5), down) / WAVE_SECS).round() as usize;
        assert_eq!([3, 5, 6, 8].map(|i| wait(i, true)), [0, 0, 1, 3]);
        assert_eq!([7, 5, 4, 2].map(|i| wait(i, false)), [0, 0, 1, 3]);
        assert_eq!(wait(500, true), WAVE_ROWS);
    }

    #[test]
    fn the_last_line_reaches_the_middle_and_a_short_lyric_stays() {
        assert_eq!(super::last_stop(360.0, 40.0, 400.0), 0.0);
        let stop = super::last_stop(1000.0, 40.0, 400.0);
        assert_eq!(1000.0 - stop + 20.0, 200.0);
    }

    #[test]
    fn rows_fade_out_at_the_edges() {
        let edge = |y, h| super::edge(y, h, 400.0, 10.0, 10.0);
        assert_eq!(edge(100.0, 40.0), 1.0);
        assert_eq!(edge(-10.0, 40.0), 1.0, "ucięty tylko odstęp nad literami");
        assert_eq!(edge(375.0, 40.0), 0.5);
        assert_eq!((edge(-20.0, 40.0), edge(395.0, 40.0)), (0.0, 0.0));
        // wiersz wyższy od szyny wypełnia ją całą
        assert_eq!(edge(-50.0, 600.0), 1.0);
    }

    #[test]
    fn the_word_being_sung_stands_out_in_every_theme() {
        // zwykły ciemny, jasny, kontrast i scena z okładki
        for (boost, stage) in [(0.0, false), (0.2, false), (0.8, false), (0.5, true), (0.8, true)] {
            assert!(unsung(boost, stage) < 0.85, "boost {boost}, scena {stage}");
        }
    }

    #[test]
    fn states_follow_the_rail() {
        assert_eq!(State::of(0, None), State::Upcoming);
        assert_eq!(State::of(1, None), State::Upcoming);
        assert_eq!(State::of(2, Some(3)), State::Past);
        assert_eq!(State::of(3, Some(3)), State::Active);
        assert_eq!(State::of(4, Some(3)), State::Next);
        assert_eq!(State::of(5, Some(3)), State::Upcoming);
    }
}
