// Tekst zsynchronizowany na warstwach DirectComposition: kafelek wiersza rysuje Slint przy zmianie stanu, a ruch
// (przewijanie, krycie, skalę) liczy DWM, więc między wierszami proces śpi. Wartości z SyncedLyricsRail.css.
use crate::blur;
use crate::layers::motion::{css_bezier, Step, SLIDE};
use crate::layers::windows::{Compositor, Node};
use crate::ui::LyricTile;
use slint::ComponentHandle;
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

struct Tile {
    px: Vec<u32>,
    w: i32,
    h: i32,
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
}

struct Row {
    text: String,
    state: State,
    /// wysokość w px fizycznych dla obecnego stanu
    h: f32,
    y: f32,
    shown: Option<Shown>,
}

pub struct Rail {
    comp: Rc<Compositor>,
    owner: HWND,
    tile: LyricTile,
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
        let tile = i_slint_backend_winit::offscreen(LyricTile::new).map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })?;
        tile.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        Ok(Rail {
            comp,
            owner,
            tile,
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
        })
    }

    /// Szerokość tekstu w px logicznych: wiersz ma padding 4 px z lewej i 6% z prawej.
    fn text_width(&self) -> f32 {
        (self.w / self.scale) * 0.94 - 4.0
    }

    fn setup_tile(&self, text: &str, look: &Look) {
        self.tile.set_text(text.into());
        self.tile.set_font_size(self.style.font * look.size);
        self.tile.set_weight(look.weight);
        self.tile.set_wrap_width(self.text_width());
        let [r, g, b] = self.style.text;
        self.tile.set_ink(slint::Color::from_rgb_u8(r, g, b));
    }

    /// Wysokość wiersza w px fizycznych: min-height 1.55 em i padding 11 px u góry i u dołu.
    fn measure(&self, text: &str, state: State) -> f32 {
        let look = state.look(self.style.boost);
        self.setup_tile(text, &look);
        let text_h = self.tile.get_text_height();
        (self.style.font * 1.55).max(text_h + 22.0) * self.scale
    }

    fn render(&self, text: &str, state: State) -> Tile {
        let look = state.look(self.style.boost);
        self.setup_tile(text, &look);
        let lh = self.tile.get_text_height();
        self.tile
            .window()
            .set_size(slint::LogicalSize::new(self.text_width(), lh));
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

    fn glow_layer(&self, group: &Node, tile: &Tile, soft: bool) -> Result<Node> {
        let [ir, ig, ib] = self.style.ink;
        let layers: Vec<(f32, [f32; 4])> = if soft {
            vec![(9.0, [ir, ig, ib, 0.1])]
        } else {
            vec![(24.0, self.style.glow), (12.0, [ir, ig, ib, 0.22])]
        };
        let (g, pad) = self.glow(tile, &layers);
        let mut node = self.comp.layer(self.owner, Some(group), &g.px, g.w, g.h)?;
        self.comp.scale_fixed(&mut node, GLOW_SHRINK as f32)?;
        node.place(4.0 * self.scale - pad, 11.0 * self.scale - pad)?;
        node.set_opacity(0.0)?;
        Ok(node)
    }

    pub fn set_lines(&mut self, lines: Vec<String>) -> Result<()> {
        self.rows = lines
            .into_iter()
            .map(|text| Row {
                h: 0.0,
                y: 0.0,
                state: State::Upcoming,
                text,
                shown: None,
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

    fn show(&mut self, i: usize) -> Result<()> {
        let (state, y, h) = (self.rows[i].state, self.rows[i].y, self.rows[i].h);
        let look = state.look(self.style.boost);
        let s = self.scale;
        if self.rows[i].shown.is_none() {
            let tile = self.render(&self.rows[i].text, state);
            let group = self.comp.group(Some(&self.track))?;
            let text = self
                .comp
                .layer(self.owner, Some(&group), &tile.px, tile.w, tile.h)?;
            text.place(4.0 * s, 11.0 * s)?;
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
            };
            shown.group.place(0.0, y + look.dy * s)?;
            let one = Step {
                at: 0.0,
                secs: 0.0,
                from: look.scale,
                to: look.scale,
                ease: SLIDE,
            };
            self.comp
                .scale(&mut shown.group, 0.0, h / 2.0, &self.comp.motion(&[one])?)?;
            if state == State::Next || state == State::Active {
                let soft = state == State::Next;
                let node = self.glow_layer(&shown.group, &tile, soft)?;
                node.set_opacity(1.0)?;
                let slot = (node, Anim::still(1.0));
                if soft {
                    shown.soft = Some(slot);
                } else {
                    shown.full = Some(slot);
                }
            }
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
        let new_face = state_look_weight(drawn.expect("pokazany"), self.style.boost)
            != (look.weight, look.size);
        let glows = state == State::Next || state == State::Active;
        let tile = (new_face || glows).then(|| self.render(&self.rows[i].text, state));
        let group = &self.rows[i].shown.as_ref().expect("pokazany").group;
        let has_soft = self.rows[i]
            .shown
            .as_ref()
            .is_some_and(|sh| sh.soft.is_some());
        let soft_new = match &tile {
            Some(t) if state == State::Next && !has_soft => Some(self.glow_layer(group, t, true)?),
            _ => None,
        };
        // aktywny dostaje świeżą poświatę z kafelka w swoim kroju; poprzednia znika razem z węzłem
        let full_new = match &tile {
            Some(t) if state == State::Active => Some(self.glow_layer(group, t, false)?),
            _ => None,
        };
        let comp = Rc::clone(&self.comp);
        let opacity = self.opacity(i, state);
        let sh = self.rows[i].shown.as_mut().expect("pokazany");
        if let Some(t) = tile.as_ref().filter(|_| new_face) {
            sh.text.update(&t.px, t.w, t.h)?;
        }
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
            comp.scale(&mut sh.group, 0.0, h / 2.0, &comp.motion(&[step])?)?;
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
