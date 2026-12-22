// Tekst zsynchronizowany na warstwach DirectComposition: kafelek wiersza rysuje Slint przy zmianie stanu, a ruch
// (przewijanie, krycie, skalę) liczy DWM, więc między wierszami proces śpi. Wartości z SyncedLyricsRail.css.
use crate::blur;
use crate::karaoke::{self, Timing};
use crate::layers::motion::{css_bezier, Step, SLIDE};
use crate::layers::windows::{Compositor, Node};
use crate::lyricsview::Verse;
use crate::paint::{compose, Painter, Tile, OUTFIT_LH};
use i_slint_core::textlayout::sharedparley::{zenith_probe_arm, zenith_probe_take, ZenithProbe};
use std::rc::Rc;
use std::time::Instant;
use windows::core::Result;
use windows::Win32::Foundation::HWND;

/// SYNCED_LYRICS_SLIDE_MS z SyncedLyricsRail.tsx.
const SLIDE_SECS: f64 = 0.6;
/// Przewijanie kółkiem: krótki dojazd jak płynne przewijanie Chromium, nie 0,6 s przejścia wierszy.
const WHEEL_SECS: f64 = 0.15;
/// Poświata jest miękka, więc wystarcza jej ćwiartka rozdzielczości powiększana przez kompozytor.
const GLOW_SHRINK: usize = 4;
/// Miękka krawędź wypełnienia (maska 0,9 em w .lyric-karaoke-clip) z pasków o malejącym kryciu: przy 26 px po ~3 px.
const FEATHER_SLICES: usize = 8;
/// Rozjazd zegara piosenki i animacji, od którego wypełnienie rusza od nowa (driveWipe: 60 ms).
const DRIFT_SECS: f64 = 0.06;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Past,
    Upcoming,
    Next,
    Active,
}

impl State {
    /// Jak w SyncedLyricsRail.tsx: przed pierwszym wierszem (idx None) wszystkie czekają i żaden nie jest „następny”.
    pub fn of(i: usize, idx: Option<usize>) -> Self {
        match idx {
            Some(a) if i == a => State::Active,
            Some(a) if i == a + 1 => State::Next,
            Some(a) if i < a => State::Past,
            _ => State::Upcoming,
        }
    }

    fn look(self, boost: f32) -> Look {
        match self {
            State::Past => Look {
                opacity: 0.0836 + boost * 0.4,
                dy: -3.0,
                scale: 0.94,
                weight: 560,
                size: 0.9,
            },
            State::Upcoming => Look {
                opacity: 0.072 + boost * 0.4,
                dy: 5.0,
                scale: 0.95,
                weight: 720,
                size: 1.0,
            },
            // 3 px wiersza i −1 px samego tekstu (.is-next .lyric-row-text)
            State::Next => Look {
                opacity: 0.46,
                dy: 2.0,
                scale: 0.985,
                weight: 620,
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

/// Część .lyric-row-stack: tekst wiersza, latynizacja, tłumaczenie, chórki.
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

    /// Latynizacja wypełnia się jak tekst (karaoke(roman) w SyncedLyricsRail.tsx), tłumaczenie i chórki stoją.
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

struct Look {
    opacity: f32,
    dy: f32,
    scale: f32,
    weight: i32,
    size: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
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
    /// poświaty ::before i ::after (skórka pixel je chowa)
    pub glows: bool,
    /// stałe krycie nieaktywnych wierszy (skórka contrast: .75), None to krycie szyny
    pub dim: Option<f32>,
}

/// Pozycja piosenki (z przesunięciem tekstu) w chwili `at` i tempo, 0 w pauzie.
#[derive(Clone, Copy)]
struct Clock {
    pos: f64,
    at: Instant,
    rate: f64,
}

impl Clock {
    fn now(&self) -> f64 {
        self.pos + self.at.elapsed().as_secs_f64() * self.rate
    }
}

/// Wypełnienie jednego wiersza ekranu: suwak jedzie z krawędzią, a treść pasków cofa się o tyle samo, więc stoi.
struct WipeRow {
    slider: Node,
    /// (pasek z przycięciem i kryciem, treść przesuwana wstecz, poświata, litery)
    slices: Vec<(Node, Node, Node, Node)>,
    frames: Vec<(f64, f32)>,
    x: f32,
    /// lewy górny róg części w wierszu, px fizyczne
    left: f32,
    top: f32,
    w: f32,
    feather: f32,
}

/// Wypełnienie aktywnego wiersza; źródła są niewidoczne, a ich piksele pokazują aliasy w paskach.
struct Wipe {
    rows: Vec<WipeRow>,
    _sources: Vec<Node>,
    start: f64,
    span: f64,
}

/// Wartość animowana przez kompozytor; proces pamięta tylko, skąd i dokąd jedzie, żeby przerwać ją w locie.
#[derive(Clone, Copy)]
struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    secs: f64,
}

impl Anim {
    fn still(v: f32) -> Self {
        Anim {
            from: v,
            to: v,
            start: Instant::now(),
            secs: SLIDE_SECS,
        }
    }

    fn now(&self) -> f32 {
        let x = (self.start.elapsed().as_secs_f64() / self.secs).min(1.0);
        self.from + (self.to - self.from) * css_bezier(0.22, 1.0, 0.36, 1.0, x) as f32
    }

    fn go(&mut self, to: f32) -> Option<Step> {
        self.go_in(to, SLIDE_SECS)
    }

    fn go_in(&mut self, to: f32, secs: f64) -> Option<Step> {
        if to == self.to {
            return None;
        }
        let from = self.now();
        *self = Anim {
            from,
            to,
            start: Instant::now(),
            secs,
        };
        Some(Step {
            at: 0.0,
            secs,
            from,
            to,
            ease: SLIDE,
        })
    }
}

/// Wypełniana część wiersza: litery w --text-strong, jej y względem tekstu wiersza, geometria z sondy i bajty słów.
struct Fill {
    tile: Tile,
    y: f32,
    probe: ZenithProbe,
    refs: Vec<Option<usize>>,
}

struct Drawn {
    /// zapas nad tekstem na kanę pierwszego wiersza, px fizyczne
    top: i32,
    face: Tile,
    /// litery tekstu i latynizacji w --text-strong bez tłumaczenia i chórków, źródło poświat; None = face
    lit: Option<Tile>,
    fills: Vec<Fill>,
}

impl Drawn {
    fn lit(&self) -> &Tile {
        self.lit.as_ref().unwrap_or(&self.face)
    }
}

struct Shown {
    group: Node,
    text: Node,
    /// ::before (następny) i ::after (aktywny) z własnym kryciem
    soft: Option<(Node, Anim)>,
    full: Option<(Node, Anim)>,
    opacity: Anim,
    dy: Anim,
    scale: Anim,
    drawn: State,
    wipe: Option<Wipe>,
}

struct Row {
    text: Verse,
    state: State,
    /// wysokość w px fizycznych dla obecnego stanu
    h: f32,
    y: f32,
    shown: Option<Shown>,
    timing: Option<Timing>,
}

pub struct Rail {
    comp: Rc<Compositor>,
    owner: HWND,
    paint: Painter,
    scale: f32,
    style: Style,
    w: f32,
    h: f32,
    _view: Node,
    track: Node,
    scroll: Anim,
    rows: Vec<Row>,
    idx: Option<usize>,
    hover: Option<usize>,
    clock: Clock,
}

impl Rail {
    /// Prostokąt (x, y, w, h) w px fizycznych okna `owner`; `scale` to skala ekranu.
    pub fn new(
        comp: Rc<Compositor>,
        owner: HWND,
        rect: [f32; 4],
        scale: f32,
        style: Style,
    ) -> Result<Self> {
        let [x, y, w, h] = rect;
        let view = comp.group(None)?;
        view.place(x, y)?;
        comp.clip(&view, 0.0, 0.0, w, h)?;
        let track = comp.group(Some(&view))?;
        let paint = Painter::new(scale)
            .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
        Ok(Rail {
            comp,
            owner,
            paint,
            scale,
            style,
            w,
            h,
            _view: view,
            track,
            scroll: Anim::still(0.0),
            rows: Vec::new(),
            idx: None,
            hover: None,
            clock: Clock {
                pos: 0.0,
                at: Instant::now(),
                rate: 0.0,
            },
        })
    }

    /// Szerokość tekstu w px logicznych: wiersz ma padding 4 px z lewej i 6% z prawej.
    fn text_width(&self) -> f32 {
        (self.w / self.scale) * 0.94 - 4.0
    }

    /// Wiersz dosunięty do prawej: drugi głos, a w oknie od prawej pierwszy.
    fn right(&self, i: usize) -> bool {
        self.rows[i].text.right != i_slint_core::mirrored()
    }

    /// Lewa krawędź tekstu w px fizycznych: drugi głos w duecie ma padding 6% z lewej i 4 px z prawej (.is-right).
    fn text_x(&self, i: usize) -> f32 {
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
        t.set_font_size(self.style.font * look.size * size);
        t.set_weight(if weight == 0 { look.weight } else { weight });
        t.set_tracking(tracking);
        t.set_italic(italic);
        t.set_right(v.right);
        let lh = match part == Part::Main && v.ruby.is_some() {
            true => 1.7,
            false => 1.38,
        };
        t.set_lhf(lh / OUTFIT_LH);
        t.set_wrap_width(self.text_width());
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
            h += self.paint.tile.get_text_height() * self.scale + gap;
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
            .snapshot(self.text_width(), self.paint.tile.get_text_height())
    }

    /// Tekst wiersza z kaną nad kanji; interlinia 1.7 jak .lyric-row:has(rt).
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
    /// (.lyric-karaoke-base: ink z kryciem 0,62), a ich litery w --text-strong i geometria idą do `fills`.
    fn draw(&self, i: usize, state: State, wipe: bool) -> Drawn {
        let v = &self.rows[i].text;
        let look = state.look(self.style.boost);
        let words = self.rows[i]
            .timing
            .as_ref()
            .map_or(&[][..], |t| &t.words[..]);
        let sung = v.text.encode_utf16().count().max(1) as f64;
        let [r, g, b] = self.style.ink;
        let base_ink = [r, g, b, (0.62 + self.style.boost).min(1.0)];
        let mut faces: Vec<(Part, Tile, i32, Option<usize>)> = Vec::new();
        let mut fills = Vec::new();
        let (mut y, mut top) = (0, 0);
        for (part, text) in parts(v) {
            if !faces.is_empty() {
                y += self.gap(&look);
            }
            let filled = wipe && part.sings() && !karaoke::rtl_first(text);
            let face = if filled {
                // wordsOf: zapis łaciński jest dłuższy od oryginału, a czas słów ten sam
                let ratio = text.encode_utf16().count() as f64 / sung;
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
        // z kaną RubyText nie daje data-text, więc wiersz nie ma poświaty (latynizacja nadal ma)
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

    /// Poświata z maski liter: warstwy text-shadow od dołu do góry, każda (σ w px logicznych, kolor RGBA).
    fn glow(&self, tile: &Tile, layers: &[(f32, [f32; 4])]) -> (Tile, f32) {
        let alpha: Vec<u8> = tile.px.iter().map(|p| (p >> 24) as u8).collect();
        let sigma_max =
            layers.iter().map(|l| l.0).fold(0.0, f32::max) * self.scale / GLOW_SHRINK as f32;
        let pad = (sigma_max * 3.0).ceil() as usize;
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

    /// Poświata ::before (miękka) albo ::after kafelka, którego lewy górny róg stoi w (x, y) wiersza.
    fn glow_layer(&self, group: &Node, tile: &Tile, soft: bool, x: f32, y: f32) -> Result<Node> {
        let [ir, ig, ib] = self.style.ink;
        let layers: Vec<(f32, [f32; 4])> = if !self.style.glows {
            Vec::new()
        } else if soft {
            vec![(9.0, [ir, ig, ib, 0.1])]
        } else {
            vec![(24.0, self.style.glow), (12.0, [ir, ig, ib, 0.22])]
        };
        let (g, pad) = self.glow(tile, &layers);
        let mut node = self.comp.layer(self.owner, Some(group), &g.px, g.w, g.h)?;
        self.comp.scale_fixed(&mut node, GLOW_SHRINK as f32)?;
        node.place(x - pad, y - pad)?;
        node.set_opacity(0.0)?;
        Ok(node)
    }

    pub fn set_lines(&mut self, lines: Vec<Verse>) -> Result<()> {
        self.rows = lines
            .into_iter()
            .map(|text| Row {
                h: 0.0,
                y: 0.0,
                state: State::Upcoming,
                text,
                shown: None,
                timing: None,
            })
            .collect();
        for i in 0..self.rows.len() {
            self.rows[i].h = self.measure(&self.rows[i].text, State::Upcoming);
        }
        self.idx = None;
        self.hover = None;
        self.scroll = Anim::still(0.0);
        self.track.place(0.0, 0.0)?;
        self.layout();
        self.sync()?;
        self.comp.commit()
    }

    fn layout(&mut self) {
        let mut y = 0.0;
        for r in &mut self.rows {
            r.y = y;
            y += r.h;
        }
    }

    /// Wysokość całej listy i docelowe przewinięcie w px fizycznych, dla paska przewijania.
    pub fn extent(&self) -> (f32, f32) {
        (self.rows.last().map_or(0.0, |l| l.y + l.h), -self.scroll.to)
    }

    /// Wiersz pod punktem `y` (px fizyczne od górnej krawędzi szyny) przy docelowym przewinięciu.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        let y = y - self.scroll.to;
        self.rows.iter().position(|r| y >= r.y && y < r.y + r.h)
    }

    /// Pozycja przewinięcia, przy której wiersz stoi na środku, w granicach listy (smoothScrollToCenter).
    fn target(&self) -> f32 {
        let Some(r) = self.idx.and_then(|i| self.rows.get(i)) else {
            return 0.0;
        };
        let total = self.rows.last().map_or(0.0, |l| l.y + l.h);
        let max = (total - self.h).max(0.0);
        (r.y - (self.h - r.h) / 2.0).clamp(0.0, max)
    }

    /// Krycie wiersza: pod myszą jaśniejszy jak button.lyric-row:hover, aktywny bez zmian.
    fn opacity(&self, i: usize, state: State) -> f32 {
        if let Some(d) = self.style.dim.filter(|_| state != State::Active) {
            return d;
        }
        match (self.hover == Some(i), state) {
            (true, State::Past) => 0.2964,
            (true, State::Upcoming) => 0.312,
            (true, State::Next) => 0.5,
            _ => state.look(self.style.boost).opacity,
        }
    }

    /// Wiersz pod myszą (`y` w px fizycznych od górnej krawędzi szyny, None poza nią).
    pub fn hover(&mut self, y: Option<f32>) -> Result<()> {
        let row = y.and_then(|y| self.row_at(y));
        if row == self.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.hover, row);
        for i in [old, row].into_iter().flatten() {
            let to = self.opacity(i, self.rows[i].state);
            let comp = Rc::clone(&self.comp);
            if let Some(sh) = self.rows[i].shown.as_mut() {
                if let Some(step) = sh.opacity.go(to) {
                    sh.group.fade(&comp.motion(&[step])?)?;
                }
            }
        }
        self.comp.commit()
    }

    /// Kółko przesuwa listę o `dy` px fizycznych (dodatnie w dół) w granicach jak overflow-y: auto;
    /// następna zmiana wiersza wraca do środka jak smoothScrollToCenter.
    pub fn scroll_by(&mut self, dy: f32) -> Result<()> {
        let total = self.rows.last().map_or(0.0, |l| l.y + l.h);
        let to = (-self.scroll.to + dy).clamp(0.0, (total - self.h).max(0.0));
        if let Some(step) = self.scroll.go_in(-to, WHEEL_SECS) {
            self.track.move_y(&self.comp.motion(&[step])?)?;
        }
        self.sync()?;
        self.comp.commit()
    }

    pub fn set_active(&mut self, idx: Option<usize>) -> Result<()> {
        if idx == self.idx {
            return Ok(());
        }
        self.idx = idx;
        for i in 0..self.rows.len() {
            let s = State::of(i, idx);
            if s != self.rows[i].state {
                self.rows[i].state = s;
                self.rows[i].h = self.measure(&self.rows[i].text, s);
            }
        }
        self.layout();
        let to = self.target();
        if let Some(step) = self.scroll.go(-to) {
            self.track.move_y(&self.comp.motion(&[step])?)?;
        }
        self.sync()?;
        self.comp.commit()
    }

    /// Węzły tylko dla wierszy w zasięgu przewijania (bieżące i docelowe okno ± pół ekranu), reszta zwalnia warstwy.
    fn sync(&mut self) -> Result<()> {
        let (a, b) = (-self.scroll.now(), -self.scroll.to);
        let lo = a.min(b) - self.h / 2.0;
        let hi = a.max(b) + self.h * 1.5;
        for i in 0..self.rows.len() {
            let near = self.rows[i].y + self.rows[i].h >= lo && self.rows[i].y <= hi;
            if !near {
                self.rows[i].shown = None;
                continue;
            }
            self.show(i)?;
        }
        Ok(())
    }

    /// Czasy wypełniania wierszy w kolejności `set_lines`; bez nich aktywny wiersz świeci od razu cały.
    pub fn set_timing(&mut self, timing: Vec<Timing>) {
        for (row, t) in self.rows.iter_mut().zip(timing) {
            row.timing = Some(t);
        }
    }

    /// Zegar piosenki z przesunięciem tekstu; wypełnienie rusza od nowa po rozjeździe, pauzie albo zmianie tempa.
    pub fn set_clock(&mut self, pos: f64, rate: f64) -> Result<()> {
        if self.clock.rate == rate && (self.clock.now() - pos).abs() <= DRIFT_SECS {
            return Ok(());
        }
        self.clock = Clock {
            pos,
            at: Instant::now(),
            rate,
        };
        let active = self.idx.and_then(|i| self.rows.get(i));
        let Some(wipe) = active.and_then(|r| r.shown.as_ref()?.wipe.as_ref()) else {
            return Ok(());
        };
        self.issue(wipe)?;
        self.comp.commit()
    }

    /// Wiersz wypełnia się, gdy są czasy, tryb tekstu nie jest lekki i któraś śpiewana część idzie od lewej.
    fn wipes(&self, i: usize) -> bool {
        let row = &self.rows[i];
        self.style.karaoke
            && row.timing.is_some()
            && parts(&row.text).any(|(p, t)| p.sings() && !karaoke::rtl_first(t))
    }

    /// Litery wypełnienia z cieniem 0 1px 2px rgb(0 0 0 / 0.7·shade) liczonym w pełnej rozdzielczości.
    fn shadowed(&self, t: &Tile) -> Tile {
        let (w, h) = (t.w as usize, t.h as usize);
        let alpha: Vec<f32> = t.px.iter().map(|p| (p >> 24) as f32 / 255.0).collect();
        let blurred = blur::gauss(&alpha, w, h, self.scale);
        let dy = self.scale.round() as usize;
        let strength = 0.7 * self.style.shade;
        let px =
            t.px.iter()
                .enumerate()
                .map(|(k, &p)| {
                    let (x, y) = (k % w, k / w);
                    let m = if y >= dy {
                        blurred[(y - dy) * w + x]
                    } else {
                        0.0
                    };
                    let ta = (p >> 24) as f32 / 255.0;
                    let a = ta + (m * strength).min(1.0) * (1.0 - ta);
                    // kolory są przemnożone przez alfę, a czarny cień nic do nich nie dodaje
                    ((a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 24 | (p & 0x00ff_ffff)
                })
                .collect();
        Tile { px, w: t.w, h: t.h }
    }

    /// Warstwy wypełnienia nad `over` (literami bazowymi) w grupie wiersza: każda śpiewana część ma własne źródło,
    /// bo pas jednej wychodzi o 0,6 em poza tekst i odsłaniałby litery drugiej.
    fn make_wipe(
        &self,
        i: usize,
        group: &Node,
        over: &Node,
        fills: &[Fill],
    ) -> Result<Option<Wipe>> {
        let row = &self.rows[i];
        let Some(timing) = row.timing.as_ref().filter(|_| !fills.is_empty()) else {
            return Ok(None);
        };
        let s = self.scale;
        let x0 = self.text_x(i);
        // pad 0,6 em i krawędź 0,9 em jak w measureRows i runTransformWipe, najmniej po 8 px
        let pad = (self.style.font * 0.6).round().max(8.0) * s;
        let feather = (self.style.font * 0.9).round().max(8.0) * s;
        let span = karaoke::span(timing.start, timing.end, &timing.words);
        let [ir, ig, ib] = self.style.ink;
        let n = FEATHER_SLICES as f32;
        let mut out = Vec::new();
        let mut sources = Vec::with_capacity(fills.len() * 2);
        for f in fills {
            let rows = karaoke::rows(&f.probe.lines, f.tile.w as f32, f.tile.h as f32, pad);
            let end = karaoke::rows_end(&rows);
            let mut marks = vec![(0.0, 0.0)];
            for (&(t, chars), r) in timing.words.iter().zip(&f.refs) {
                let px = match r.and_then(|k| f.probe.carets.get(k)) {
                    _ if chars < 1 => 0.0,
                    Some(&(line, x)) => karaoke::axis_px(&rows, line, x),
                    None => end,
                };
                marks.push((t.min(span), px));
            }
            marks.push((span, end));
            let fill = self.shadowed(&f.tile);
            let (glow, gpad) = self.glow(&f.tile, &[(11.0, [ir, ig, ib, 0.28])]);
            let src_text = self
                .comp
                .layer(self.owner, Some(group), &fill.px, fill.w, fill.h)?;
            src_text.set_opacity(0.0)?;
            let src_glow = self
                .comp
                .layer(self.owner, Some(group), &glow.px, glow.w, glow.h)?;
            src_glow.set_opacity(0.0)?;
            for r in &rows {
                let lead = r.x.min(24.0 * s);
                let full = r.w + lead + feather;
                let slider = self.comp.group_over(group, over)?;
                slider.place(x0 + r.x, 11.0 * s + f.y)?;
                let mut slices = Vec::with_capacity(FEATHER_SLICES + 1);
                for k in 0..=FEATHER_SLICES {
                    // pasek 0 to pełne wypełnienie do początku krawędzi, kolejne coraz słabiej do jej końca
                    let (x0, x1, o) = match k {
                        0 => (-full, -feather, 1.0),
                        _ => {
                            let j = (k - 1) as f32;
                            let at = |q: f32| -feather + feather * q / n;
                            (at(j), at(j + 1.0), 1.0 - (j + 0.5) / n)
                        }
                    };
                    let slice = self.comp.group(Some(&slider))?;
                    self.comp.clip(&slice, x0, r.y0, x1 - x0, r.y1 - r.y0)?;
                    if o < 1.0 {
                        slice.set_opacity(o)?;
                    }
                    let content = self.comp.group(Some(&slice))?;
                    let mut g = self.comp.alias(&content, &src_glow, None)?;
                    self.comp.scale_fixed(&mut g, GLOW_SHRINK as f32)?;
                    g.place(-gpad, -gpad)?;
                    let t = self.comp.alias(&content, &src_text, Some(&g))?;
                    slices.push((slice, content, g, t));
                }
                out.push(WipeRow {
                    slider,
                    slices,
                    frames: karaoke::row_frames(&marks, span, r.at, r.w),
                    x: r.x,
                    left: x0,
                    top: 11.0 * s + f.y,
                    w: r.w,
                    feather,
                });
            }
            sources.extend([src_text, src_glow]);
        }
        let wipe = Wipe {
            rows: out,
            _sources: sources,
            start: timing.start,
            span,
        };
        self.issue(&wipe)?;
        Ok(Some(wipe))
    }

    /// Krawędź wypełnienia R = x + (w + krawędź)·część; suwak jedzie z nią, treść pasków o tyle samo wstecz.
    fn issue(&self, wipe: &Wipe) -> Result<()> {
        let pos = self.clock.now() - wipe.start;
        let rate = self.clock.rate;
        for r in &wipe.rows {
            let reach = |p: f32| r.x + (r.w + r.feather) * p;
            let (a_now, a) = karaoke::curve(&r.frames, wipe.span, pos, rate, |p| r.left + reach(p));
            let (b_now, b) = karaoke::curve(&r.frames, wipe.span, pos, rate, |p| -reach(p));
            match a {
                Some((parts, at, end)) => r.slider.move_x(&self.comp.curve(&parts, at, end)?)?,
                None => r.slider.place(a_now, r.top)?,
            }
            let b = match b {
                Some((parts, at, end)) => Some(self.comp.curve(&parts, at, end)?),
                None => None,
            };
            for (_, content, _, _) in &r.slices {
                match &b {
                    Some(anim) => content.move_x(anim)?,
                    None => content.place(b_now, 0.0)?,
                }
            }
        }
        Ok(())
    }

    fn show(&mut self, i: usize) -> Result<()> {
        let (state, y, h) = (self.rows[i].state, self.rows[i].y, self.rows[i].h);
        let look = state.look(self.style.boost);
        let s = self.scale;
        let x = self.text_x(i);
        // transform-origin: left center, drugi głos right center
        let origin = if self.right(i) { self.w } else { 0.0 };
        if self.rows[i].shown.is_none() {
            let d = self.draw(i, state, state == State::Active && self.wipes(i));
            let group = self.comp.group(Some(&self.track))?;
            let text = self
                .comp
                .layer(self.owner, Some(&group), &d.face.px, d.face.w, d.face.h)?;
            let top = 11.0 * s - d.top as f32;
            text.place(x, top)?;
            let opacity = self.opacity(i, state);
            group.set_opacity(opacity)?;
            let mut shown = Shown {
                group,
                text,
                soft: None,
                full: None,
                opacity: Anim::still(opacity),
                dy: Anim::still(look.dy * s),
                scale: Anim::still(look.scale),
                drawn: state,
                wipe: None,
            };
            shown.group.place(0.0, y + look.dy * s)?;
            let one = Step {
                at: 0.0,
                secs: 0.0,
                from: look.scale,
                to: look.scale,
                ease: SLIDE,
            };
            self.comp.scale(
                &mut shown.group,
                origin,
                h / 2.0,
                &self.comp.motion(&[one])?,
            )?;
            if state == State::Next || state == State::Active {
                let soft = state == State::Next;
                let node = self.glow_layer(&shown.group, d.lit(), soft, x, top)?;
                node.set_opacity(1.0)?;
                let slot = (node, Anim::still(1.0));
                if soft {
                    shown.soft = Some(slot);
                } else {
                    shown.full = Some(slot);
                }
            }
            shown.wipe = self.make_wipe(i, &shown.group, &shown.text, &d.fills)?;
            self.rows[i].shown = Some(shown);
            return Ok(());
        }
        let drawn = self.rows[i].shown.as_ref().map(|sh| sh.drawn);
        if drawn == Some(state) {
            // inny wiersz zmienił wysokość: przesunięcie jest natychmiastowe jak w układzie CSS
            let sh = self.rows[i].shown.as_ref().expect("sprawdzone wyżej");
            sh.group.place(0.0, y + sh.dy.to)?;
            return Ok(());
        }
        let had_wipe = self.rows[i]
            .shown
            .as_ref()
            .is_some_and(|sh| sh.wipe.is_some());
        let karaoke = state == State::Active && self.wipes(i);
        // nieśpiewana część aktywnego wiersza ma inny kolor niż reszta, więc wejście i wyjście z niej rysuje kafelek od nowa
        let new_face = state_look_weight(drawn.expect("pokazany"), self.style.boost)
            != (look.weight, look.size)
            || had_wipe
            || karaoke;
        let glows = state == State::Next || state == State::Active;
        let d = (new_face || glows).then(|| self.draw(i, state, karaoke));
        let wipe = match &d {
            Some(d) if karaoke => {
                let sh = self.rows[i].shown.as_ref().expect("pokazany");
                self.make_wipe(i, &sh.group, &sh.text, &d.fills)?
            }
            _ => None,
        };
        let group = &self.rows[i].shown.as_ref().expect("pokazany").group;
        let has_soft = self.rows[i]
            .shown
            .as_ref()
            .is_some_and(|sh| sh.soft.is_some());
        let top = d.as_ref().map_or(11.0 * s, |d| 11.0 * s - d.top as f32);
        let soft_new = match &d {
            Some(d) if state == State::Next && !has_soft => {
                Some(self.glow_layer(group, d.lit(), true, x, top)?)
            }
            _ => None,
        };
        // aktywny dostaje świeżą poświatę z kafelka w swoim kroju; poprzednia znika razem z węzłem
        let full_new = match &d {
            Some(d) if state == State::Active => {
                Some(self.glow_layer(group, d.lit(), false, x, top)?)
            }
            _ => None,
        };
        let comp = Rc::clone(&self.comp);
        let opacity = self.opacity(i, state);
        let sh = self.rows[i].shown.as_mut().expect("pokazany");
        if let Some(t) = d.as_ref().map(|d| &d.face).filter(|_| new_face) {
            sh.text.update(&t.px, t.w, t.h)?;
            // zapas na kanę zależy od rozmiaru liter, a ten od stanu
            sh.text.place(x, top)?;
        }
        sh.wipe = wipe;
        if let Some(n) = soft_new {
            sh.soft = Some((n, Anim::still(0.0)));
        }
        if let Some(n) = full_new {
            sh.full = Some((n, Anim::still(0.0)));
        }
        if let Some(step) = sh.opacity.go(opacity) {
            sh.group.fade(&comp.motion(&[step])?)?;
        }
        if let Some(step) = sh.dy.go(look.dy * s) {
            let step = Step {
                from: step.from + y,
                to: step.to + y,
                ..step
            };
            sh.group.move_y(&comp.motion(&[step])?)?;
        } else {
            sh.group.place(0.0, y + sh.dy.to)?;
        }
        if let Some(step) = sh.scale.go(look.scale) {
            comp.scale(&mut sh.group, origin, h / 2.0, &comp.motion(&[step])?)?;
        }
        for (slot, on) in [
            (&mut sh.soft, state == State::Next),
            (&mut sh.full, state == State::Active),
        ] {
            if let Some((node, anim)) = slot {
                if let Some(step) = anim.go(if on { 1.0 } else { 0.0 }) {
                    node.fade(&comp.motion(&[step])?)?;
                }
            }
        }
        sh.drawn = state;
        Ok(())
    }
}

fn state_look_weight(s: State, boost: f32) -> (i32, f32) {
    let l = s.look(boost);
    (l.weight, l.size)
}

#[cfg(test)]
mod tests {
    use super::State;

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
