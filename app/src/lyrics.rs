// Tekst zsynchronizowany na warstwach DirectComposition: kafelki z `lyricsheet` ruszają się same, bo przewijanie,
// krycie, skalę i wypełnianie liczy DWM, więc między wierszami proces śpi.
use crate::karaoke::{self, Timing};
use crate::layers::motion::{Anim, Ease, Step};
use crate::layers::windows::{Compositor, Node};
use crate::lyricsheet::*;
use crate::lyricsview::Verse;
use crate::paint::Tile;
use std::rc::Rc;
use std::time::{Duration, Instant};
pub use windows::core::Result;
use windows::Win32::Foundation::HWND;

/// Stary krój liter znika pod nowym, zanim wiersz dojedzie na miejsce.
const SWAP_SECS: f64 = 0.24;
/// Miękka krawędź wypełnienia (maska 0,9 em w .lyric-karaoke-clip) z pasków o malejącym kryciu: przy 26 px po ~3 px.
const FEATHER_SLICES: usize = 8;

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

/// Litery wiersza w jednym kroju razem z ich wypełnieniem.
struct Face {
    body: Node,
    _text: Node,
    wipe: Option<Wipe>,
    /// lewy górny róg i szerokość kafelka w wierszu, px fizyczne
    at: (f32, f32),
    w: f32,
}

struct Shown {
    group: Node,
    face: Face,
    /// poprzedni krój, który znika pod nowym, i chwila, od której go nie widać
    old: Option<(Face, Instant)>,
    /// ::before (następny) i ::after (aktywny) z własnym kryciem
    soft: Option<(Node, Anim)>,
    full: Option<(Node, Anim)>,
    opacity: Anim,
    /// y na liście razem z przesunięciem stanu
    y: Anim,
    /// wysokość wiersza, dla której liczą się `y` i `scale`
    h: f32,
    scale: Anim,
    drawn: State,
}

/// Świeżo narysowane warstwy wiersza; `group` tylko dla dotąd niepokazanego.
#[derive(Default)]
struct Fresh {
    group: Option<Node>,
    face: Option<Face>,
    glow: Option<Node>,
}

pub struct Rail {
    comp: Rc<Compositor>,
    owner: HWND,
    view: Node,
    track: Node,
    sheet: Sheet<Shown>,
}

/// Zmiany warstw po zniknięciu szyny.
pub fn flush() {
    crate::layers::windows::existing().map(|c| c.commit());
}

impl Rail {
    pub fn open(w: &crate::ui::AppWindow, rect: [f32; 4], scale: f32, style: Style) -> Result<Self> {
        let owner = crate::chrome::hwnd_of(w)
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_HANDLE))?;
        Self::new(crate::layers::windows::shared(owner)?, owner, rect, scale, style)
    }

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
        let sheet = Sheet::new(w, h, scale, style, false)
            .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
        Ok(Rail { comp, owner, view, track, sheet })
    }

    /// Poświata ::before (miękka) albo ::after kafelka, którego lewy górny róg stoi w (x, y) wiersza.
    fn glow_layer(&self, group: &Node, tile: &Tile, soft: bool, x: f32, y: f32) -> Result<Node> {
        let (g, pad) = self.sheet.glow(tile, &self.sheet.halo(soft));
        let mut node = self.comp.layer(self.owner, Some(group), &g.px, g.w, g.h)?;
        self.comp.scale_fixed(&mut node, GLOW_SHRINK as f32)?;
        node.place(x - pad, y - pad)?;
        node.set_opacity(0.0)?;
        Ok(node)
    }

    /// Wiersze z czasami wypełniania (puste: aktywny świeci od razu cały), od razu ustawione na `idx`.
    pub fn set_lines(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) -> Result<()> {
        self.sheet.fill(lines, timing, idx);
        let to = -self.sheet.scroll.to();
        self.track.place(0.0, -to)?;
        self.sync(to, 0.0)?;
        self.comp.commit()
    }

    /// Świeży tekst wchodzi łagodnie; po zmianie rozmiaru okna stoi od razu.
    pub fn enter(&self) -> Result<()> {
        self.view.fade(&self.comp.motion(&[Step { at: 0.0, secs: 0.3, from: 0.0, to: 1.0, ease: Ease::Linear }])?)?;
        self.comp.commit()
    }

    /// Wiersz pod myszą (`y` w px fizycznych od górnej krawędzi szyny, None poza nią).
    pub fn hover(&mut self, y: Option<f32>) -> Result<()> {
        let row = y.and_then(|y| self.sheet.row_at(y));
        if row == self.sheet.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.sheet.hover, row);
        for i in [old, row].into_iter().flatten() {
            let to = self.sheet.opacity(i, self.sheet.rows[i].state);
            let comp = Rc::clone(&self.comp);
            if let Some(sh) = self.sheet.rows[i].shown.as_mut() {
                if let Some(step) = sh.opacity.go(to, 0.0, WHEEL_SECS) {
                    sh.group.fade(&comp.motion(&[step])?)?;
                }
            }
        }
        self.comp.commit()
    }

    /// Kółko przesuwa listę o `dy` px fizycznych (dodatnie w dół) w granicach jak overflow-y: auto;
    /// następna zmiana wiersza wraca do środka jak smoothScrollToCenter.
    pub fn scroll_by(&mut self, dy: f32) -> Result<()> {
        let to = self.sheet.wheel_to(dy);
        let from = -self.sheet.scroll.now();
        if let Some(step) = self.sheet.scroll.go(-to, 0.0, WHEEL_SECS) {
            self.track.move_y(&self.comp.motion(&[step])?)?;
        }
        self.sync(from, 0.0)?;
        self.comp.commit()
    }

    pub fn set_active(&mut self, idx: Option<usize>) -> Result<()> {
        if idx == self.sheet.idx {
            return Ok(());
        }
        let shift = self.sheet.activate(idx);
        let to = -self.sheet.scroll.to();
        self.track.place(0.0, -to)?;
        self.sync(to - shift, shift)?;
        self.comp.commit()
    }

    /// Węzły tylko dla wierszy w zasięgu przewijania od `from` (± pół ekranu), reszta zwalnia warstwy.
    /// `shift` to przeskok listy, który wiersze nadrabiają falą.
    fn sync(&mut self, from: f32, shift: f32) -> Result<()> {
        let near = self.sheet.near(from);
        let now = Instant::now();
        for sh in self.sheet.rows.iter_mut().filter_map(|r| r.shown.as_mut()) {
            sh.old.take_if(|(_, gone)| now > *gone);
        }
        // najpierw rysowanie, potem ruch: rysunek trwa milisekundy i rozjechałby wiersze ruszające razem
        let fresh = near.iter().map(|&i| self.draw_new(i)).collect::<Result<Vec<_>>>()?;
        for (&i, new) in near.iter().zip(fresh) {
            let wait = if shift == 0.0 { 0.0 } else { wave_wait(i, self.sheet.idx, shift > 0.0) };
            self.show(i, new, shift, wait)?;
        }
        Ok(())
    }

    /// Zegar piosenki z przesunięciem tekstu; wypełnienie rusza od nowa po rozjeździe, pauzie albo zmianie tempa.
    pub fn set_clock(&mut self, pos: f64, rate: f64) -> Result<()> {
        if !self.sheet.retime(pos, rate) {
            return Ok(());
        }
        let active = self.sheet.idx.and_then(|i| self.sheet.rows.get(i));
        let Some(wipe) = active.and_then(|r| r.shown.as_ref()?.face.wipe.as_ref()) else {
            return Ok(());
        };
        self.issue(wipe)?;
        self.comp.commit()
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
        let row = &self.sheet.rows[i];
        let Some(timing) = row.timing.as_ref().filter(|_| !fills.is_empty()) else {
            return Ok(None);
        };
        let s = self.sheet.scale;
        let x0 = self.sheet.text_x(i);
        let feather = self.sheet.feather();
        let mut span = 0.0;
        let [ir, ig, ib] = self.sheet.style.ink;
        let n = FEATHER_SLICES as f32;
        let mut out = Vec::new();
        let mut sources = Vec::with_capacity(fills.len() * 2);
        for f in fills {
            let (rows, secs) = self.sheet.sweep(timing, f);
            span = secs;
            let fill = self.sheet.shadowed(&f.tile);
            let (glow, gpad) = self.sheet.glow(&f.tile, &[(11.0, [ir, ig, ib, 0.28])]);
            let src_text = self
                .comp
                .layer(self.owner, Some(group), &fill.px, fill.w, fill.h)?;
            src_text.set_opacity(0.0)?;
            let src_glow = self
                .comp
                .layer(self.owner, Some(group), &glow.px, glow.w, glow.h)?;
            src_glow.set_opacity(0.0)?;
            for (r, frames) in rows {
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
                    frames,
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
        let pos = self.sheet.clock.now() - wipe.start;
        let rate = self.sheet.clock.rate;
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

    /// Kafelek kroju w grupie wiersza, nad `under`, razem z wypełnieniem.
    fn make_face(&self, i: usize, group: &Node, under: Option<&Face>, d: &Drawn) -> Result<Face> {
        let body = match under {
            Some(f) => self.comp.group_over(group, &f.body)?,
            None => self.comp.group(Some(group))?,
        };
        let at = (self.sheet.text_x(i), 11.0 * self.sheet.scale - d.top as f32);
        let t = &d.face;
        let text = self.comp.layer(self.owner, Some(&body), &t.px, t.w, t.h)?;
        text.place(at.0, at.1)?;
        let wipe = self.make_wipe(i, &body, &text, &d.fills)?;
        Ok(Face { body, _text: text, wipe, at, w: t.w as f32 })
    }

    /// Rysuje to, czego brakuje wierszowi w jego nowym stanie; bez ruchu i bez pokazywania.
    fn draw_new(&self, i: usize) -> Result<Fresh> {
        let state = self.sheet.rows[i].state;
        let karaoke = state == State::Active && self.sheet.wipes(i);
        let sh = self.sheet.rows[i].shown.as_ref();
        if sh.is_some_and(|sh| sh.drawn == state) {
            return Ok(Fresh::default());
        }
        let boost = self.sheet.style.boost;
        // nieśpiewana część aktywnego wiersza ma inny kolor niż reszta, więc wejście i wyjście z niej to nowy kafelek
        let new_face = karaoke
            || sh.is_none_or(|sh| sh.face.wipe.is_some() || face_look(sh.drawn, boost) != face_look(state, boost));
        let (soft, full) = (state == State::Next, state == State::Active);
        // aktywny dostaje świeżą poświatę z kafelka w swoim kroju, a miękka z poprzedniego razu się nadaje
        let glows = full || soft && sh.is_none_or(|sh| sh.soft.is_none());
        if !new_face && !glows {
            return Ok(Fresh::default());
        }
        let d = self.sheet.draw(i, state, karaoke);
        let made = match sh {
            None => Some(self.comp.group(Some(&self.track))?),
            Some(_) => None,
        };
        let group = made.as_ref().or(sh.map(|sh| &sh.group)).expect("nowa albo pokazana");
        let face = match new_face {
            true => Some(self.make_face(i, group, sh.map(|sh| &sh.face), &d)?),
            false => None,
        };
        let (x, top) = (self.sheet.text_x(i), 11.0 * self.sheet.scale - d.top as f32);
        let glow = match glows {
            true => Some(self.glow_layer(group, d.lit(), soft, x, top)?),
            false => None,
        };
        Ok(Fresh { group: made, face, glow })
    }

    /// Ustawia wiersz i puszcza jego ruch: nowy pojawia się od razu w swoim stanie, pokazany do niego przechodzi.
    fn show(&mut self, i: usize, new: Fresh, shift: f32, wait: f64) -> Result<()> {
        let (state, y, h) = (self.sheet.rows[i].state, self.sheet.rows[i].y, self.sheet.rows[i].h);
        let look = state.look(self.sheet.style.boost);
        let y = y + look.dy * self.sheet.scale;
        // transform-origin: left center, drugi głos right center
        let right = self.sheet.right(i);
        let origin = if right { self.sheet.w } else { 0.0 };
        let opacity = self.sheet.opacity(i, state);
        let comp = Rc::clone(&self.comp);
        if let Fresh { group: Some(mut group), face: Some(face), glow } = new {
            let mut at = Anim::still(y);
            group.place(0.0, y)?;
            if shift != 0.0 {
                group.move_y(&comp.motion(&[at.go_from(y + shift, y, wait, SLIDE_SECS)])?)?;
            }
            group.set_opacity(opacity)?;
            let one = Step { at: 0.0, secs: 0.0, from: look.scale, to: look.scale, ease: Ease::Linear };
            comp.scale(&mut group, origin, h / 2.0, &comp.motion(&[one])?)?;
            let glow = match glow {
                Some(n) => {
                    n.set_opacity(1.0)?;
                    Some((n, Anim::still(1.0)))
                }
                None => None,
            };
            let (soft, full) = if state == State::Next { (glow, None) } else { (None, glow) };
            self.sheet.rows[i].shown = Some(Shown {
                group,
                face,
                old: None,
                soft,
                full,
                opacity: Anim::still(opacity),
                y: at,
                h,
                scale: Anim::still(look.scale),
                drawn: state,
            });
            return Ok(());
        }
        let old_look = self.sheet.rows[i].shown.as_ref().map(|sh| sh.drawn.look(self.sheet.style.boost));
        let sh = self.sheet.rows[i].shown.as_mut().expect("nowy obsłużony wyżej");
        let (mut from_y, mut from_scale) = (sh.y.now() + shift, sh.scale.now());
        let swapped = new.face.is_some();
        if let Some(face) = new.face {
            // nowy krój startuje w rozmiarze i miejscu, w których stoi stary
            let k = look.size / old_look.map_or(look.size, |l| l.size);
            let line = face.at.1;
            from_y += scaled(sh.h, from_scale, line) - scaled(h, from_scale / k, line);
            from_scale /= k;
            let mut old = std::mem::replace(&mut sh.face, face);
            comp.scale_fixed(&mut old.body, k)?;
            let x = if right { old.at.0 + old.w } else { old.at.0 };
            old.body.place(x * (1.0 - k), old.at.1 * (1.0 - k))?;
            let swap = |at, from, to| [Step { at, secs: SWAP_SECS, from, to, ease: Ease::Linear }];
            sh.face.body.fade(&comp.motion(&swap(wait, 0.0, 1.0))?)?;
            // stary schodzi dopiero pod gotowym nowym, bo dwa półprzezroczyste razem przygasłyby w połowie
            old.body.fade(&comp.motion(&swap(wait + SWAP_SECS * 0.6, 1.0, 0.0))?)?;
            let gone = Duration::from_secs_f64(wait + SWAP_SECS * 1.6 + 0.1);
            sh.old = Some((old, Instant::now() + gone));
        }
        sh.h = h;
        if let Some(n) = new.glow {
            let slot = if state == State::Next { &mut sh.soft } else { &mut sh.full };
            *slot = Some((n, Anim::still(0.0)));
        }
        if let Some(step) = sh.opacity.go(opacity, wait, SLIDE_SECS) {
            sh.group.fade(&comp.motion(&[step])?)?;
        }
        if swapped || shift != 0.0 || sh.y.to() != y {
            sh.group.move_y(&comp.motion(&[sh.y.go_from(from_y, y, wait, SLIDE_SECS)])?)?;
        }
        if swapped || sh.scale.to() != look.scale {
            let step = sh.scale.go_from(from_scale, look.scale, wait, SLIDE_SECS);
            comp.scale(&mut sh.group, origin, h / 2.0, &comp.motion(&[step])?)?;
        }
        for (slot, on) in [
            (&mut sh.soft, state == State::Next),
            (&mut sh.full, state == State::Active),
        ] {
            if let Some((node, anim)) = slot {
                if let Some(step) = anim.go(if on { 1.0 } else { 0.0 }, wait, SLIDE_SECS) {
                    node.fade(&comp.motion(&[step])?)?;
                }
            }
        }
        sh.drawn = state;
        Ok(())
    }

    /// Wysokość całej listy i docelowe przewinięcie w px fizycznych, dla paska przewijania.
    pub fn extent(&self) -> (f32, f32) {
        self.sheet.extent()
    }

    /// Wiersz pod punktem `y` (px fizyczne od górnej krawędzi szyny) przy docelowym przewinięciu.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        self.sheet.row_at(y)
    }
}
