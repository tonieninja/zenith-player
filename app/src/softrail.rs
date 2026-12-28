// Tekst zsynchronizowany tam, gdzie nie ma kompozytora Windows: te same kafelki co w `lyrics`, ale rusza nimi Slint
// (ui/rail.slint), a wypełnianie słów dorysowuje timer tylko wtedy, gdy wiersz jest śpiewany.
use crate::blur;
use crate::karaoke;
use crate::lyricsheet::*;
use crate::lyricsview::Verse;
use crate::paint::{image, Tile};
use crate::ui::{AppWindow, Rail as Ui, RailRow, RailTile};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub type Result<T> = std::result::Result<T, String>;

const SLIDE_MS: i64 = 650;
const WHEEL_MS: i64 = 200;
/// Klatka wypełniania; 60 razy na sekundę przesuwa krawędź o 2–4 px.
const FRAME: Duration = Duration::from_millis(16);

/// Zmiana widoku zwolniła szynę; tu nie ma kompozytora, który trzeba by o tym powiadomić.
pub fn flush() {}

/// Śpiewana część: litery z cieniem i poświatą, jej y w kafelku i wiersze ekranu z klatkami.
struct Part {
    lit: Tile,
    y: i32,
    rows: Vec<Sweep>,
}

/// Wypełniany wiersz `i`: jego kafelek bez wypełnienia i to, co się na nim odsłania.
struct Live {
    i: usize,
    base: Tile,
    parts: Vec<Part>,
    feather: f32,
    start: f64,
    span: f64,
    clock: Clock,
}

impl Live {
    fn done(&self) -> bool {
        self.clock.rate <= 0.0 || self.clock.now() - self.start >= self.span
    }

    fn frame(&self) -> Tile {
        let t = (self.clock.now() - self.start).clamp(0.0, self.span);
        let mut out = Tile { px: self.base.px.clone(), w: self.base.w, h: self.base.h };
        for p in &self.parts {
            for (r, frames) in &p.rows {
                let part = karaoke::part_at(frames, self.span, t);
                let edge = r.x + (r.w + self.feather) * part;
                if part > 0.0 {
                    reveal(&mut out, &p.lit, p.y, (r.y0, r.y1), edge, self.feather);
                }
            }
        }
        out
    }
}

/// Kładzie `lit` na `dst` do krawędzi `edge`, która na długości `feather` przechodzi w przezroczystość.
fn reveal(dst: &mut Tile, lit: &Tile, top: i32, (y0, y1): (f32, f32), edge: f32, feather: f32) {
    let cols = (edge.ceil().max(0.0) as i32).min(lit.w).min(dst.w);
    for y in (y0 as i32).max(0)..(y1 as i32).min(lit.h) {
        let to = y + top;
        if to < 0 || to >= dst.h {
            continue;
        }
        for x in 0..cols {
            let s = lit.px[(y * lit.w + x) as usize];
            let m = (((edge - x as f32) / feather).clamp(0.0, 1.0) * 256.0) as u32;
            if s >> 24 == 0 || m == 0 {
                continue;
            }
            let d = &mut dst.px[(to * dst.w + x) as usize];
            let keep = 255 - (((s >> 24) * m) >> 8);
            let ch = |k: u32| ((((s >> k & 255) * m) >> 8) + ((*d >> k & 255) * keep + 127) / 255).min(255);
            *d = ch(24) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
        }
    }
}

/// Litery wypełnienia z cieniem, a pod nimi poświata `ink` o kryciu 0,28 (σ 11 px).
fn lit(sheet: &Sheet<Shown>, t: &Tile) -> Tile {
    let mut out = sheet.shadowed(t);
    let alpha: Vec<f32> = t.px.iter().map(|p| (p >> 24) as f32 / 255.0).collect();
    let glow = blur::gauss(&alpha, t.w as usize, t.h as usize, 11.0 * sheet.scale);
    let [r, g, b] = sheet.style.ink;
    for (p, m) in out.px.iter_mut().zip(glow) {
        let ta = (*p >> 24) as f32 / 255.0;
        let a = m * 0.28 * (1.0 - ta);
        let ch = |k: u32, c: f32| (((*p >> k & 255) as f32 + c * a * 255.0).min(255.0) as u32) << k;
        *p = ch(24, 1.0) | ch(16, r) | ch(8, g) | ch(0, b);
    }
    out
}

struct Shown {
    drawn: State,
    haze: f32,
}

pub struct Rail {
    window: slint::Weak<AppWindow>,
    sheet: Sheet<Shown>,
    model: Rc<VecModel<RailRow>>,
    live: Rc<RefCell<Option<Live>>>,
    timer: Rc<Timer>,
}

impl Drop for Rail {
    fn drop(&mut self) {
        self.timer.stop();
        if let Some(w) = self.window.upgrade() {
            w.global::<Ui>().set_rows(ModelRc::default());
            w.global::<Ui>().set_shown(false);
        }
    }
}

impl Rail {
    /// Prostokąt (x, y, w, h) w px fizycznych okna; miejsce w oknie zna już układ Slinta.
    pub fn open(w: &AppWindow, [_, _, width, height]: [f32; 4], scale: f32, style: Style) -> Result<Self> {
        let model = Rc::new(VecModel::default());
        w.global::<Ui>().set_rows(model.clone().into());
        w.global::<Ui>().set_shown(true);
        Ok(Rail {
            window: w.as_weak(),
            sheet: Sheet::new(width, height, scale, style, true)?,
            model,
            live: Rc::default(),
            timer: Rc::new(Timer::default()),
        })
    }

    /// Wiersze z czasami wypełniania, od razu ustawione na `idx`.
    pub fn set_lines(&mut self, lines: Vec<Verse>, timing: Vec<karaoke::Timing>, idx: Option<usize>) -> Result<()> {
        self.sheet.fill(lines, timing, idx);
        self.model.set_vec(vec![RailRow::default(); self.sheet.rows.len()]);
        self.sync(-self.sheet.scroll.to(), 0.0, SLIDE_MS);
        Ok(())
    }

    /// Miejsce szyny zna tu układ okna, więc przesuwa się sama.
    pub fn shift(&mut self, _: [f32; 4]) -> Result<()> {
        Ok(())
    }

    /// Świeży tekst wchodzi łagodnie: krycie jedzie od zera, gdy szyna pokaże się dopiero w następnym obiegu.
    pub fn enter(&self) -> Result<()> {
        if let Some(w) = self.window.upgrade() {
            w.global::<Ui>().set_shown(false);
            let weak = self.window.clone();
            Timer::single_shot(FRAME, move || {
                if let Some(w) = weak.upgrade() {
                    w.global::<Ui>().set_shown(true);
                }
            });
        }
        Ok(())
    }

    pub fn extent(&self) -> (f32, f32) {
        self.sheet.extent()
    }

    pub fn row_at(&self, y: f32) -> Option<usize> {
        self.sheet.row_at(y)
    }

    /// Wiersz pod myszą (`y` w px fizycznych od górnej krawędzi szyny, None poza nią).
    pub fn hover(&mut self, y: Option<f32>) -> Result<()> {
        let row = y.and_then(|y| self.sheet.row_at(y));
        if row != self.sheet.hover {
            self.sheet.hover = row;
            self.sync(-self.sheet.scroll.to(), 0.0, WHEEL_MS);
        }
        Ok(())
    }

    pub fn scroll_by(&mut self, dy: f32) -> Result<()> {
        self.sheet.away = Some(std::time::Instant::now());
        let from = -self.sheet.scroll.to();
        self.sheet.scroll = crate::layers::motion::Anim::still(-self.sheet.wheel_to(dy));
        self.sync(from, 0.0, WHEEL_MS);
        Ok(())
    }

    pub fn leave(self) -> Result<()> {
        Ok(())
    }

    pub fn follow(&mut self) {
        self.sheet.away = None;
    }

    pub fn set_active(&mut self, idx: Option<usize>) -> Result<()> {
        if idx != self.sheet.idx {
            let shift = self.sheet.activate(idx);
            self.sync(-self.sheet.scroll.to() - shift, shift, SLIDE_MS);
        }
        Ok(())
    }

    /// Zegar piosenki z przesunięciem tekstu; wypełnienie rusza od nowa po rozjeździe, pauzie albo zmianie tempa.
    pub fn set_clock(&mut self, pos: f64, rate: f64) -> Result<()> {
        if self.sheet.retime(pos, rate) {
            if let Some(l) = self.live.borrow_mut().as_mut() {
                l.clock = self.sheet.clock;
            }
            self.sing();
        }
        Ok(())
    }

    fn sync(&mut self, from: f32, shift: f32, ms: i64) {
        if let Some(w) = self.window.upgrade() {
            w.global::<Ui>().set_time(ms);
        }
        let near = self.sheet.near(from);
        let mut next = near.iter().copied().peekable();
        for i in 0..self.sheet.rows.len() {
            if next.next_if_eq(&i).is_some() {
                let wait = if shift == 0.0 { 0.0 } else { wave_wait(i, self.sheet.idx, shift > 0.0) };
                self.show(i, wait);
            } else if self.model.row_data(i).is_some_and(|r| r.near) {
                self.model.set_row_data(i, RailRow::default());
            }
        }
        let gone = |l: &Live| self.sheet.rows.get(l.i).is_none_or(|r| r.state != State::Active || r.shown.is_none());
        self.live.borrow_mut().take_if(|l| gone(l));
        self.sing();
    }

    fn show(&mut self, i: usize, wait: f64) {
        let Some(mut row) = self.model.row_data(i) else { return };
        let (state, k) = (self.sheet.rows[i].state, self.sheet.scale);
        let look = state.look(self.sheet.style.boost);
        let haze = self.sheet.haze(i);
        if self.sheet.rows[i].shown.as_ref().is_none_or(|sh| sh.drawn != state || sh.haze != haze) {
            self.redraw(i, state, &mut row);
            self.sheet.rows[i].shown = Some(Shown { drawn: state, haze });
        }
        row.near = true;
        row.y = (self.sheet.rows[i].y + self.sheet.scroll.to()) / k + look.dy;
        row.wait = (wait * 1000.0) as i64;
        row.opacity = self.sheet.opacity(i, state);
        row.soft_on = state == State::Next;
        row.full_on = state == State::Active;
        self.model.set_row_data(i, row);
    }

    /// Kafelek w nowym stanie trafia do ukrytego kroju, który potem przenika przez stary.
    fn redraw(&self, i: usize, state: State, row: &mut RailRow) {
        let s = &self.sheet;
        let k = s.scale;
        let look = state.look(s.style.boost);
        let sings = state == State::Active && s.wipes(i);
        let d = s.draw(i, state, sings);
        let zoom = s.zoom(&look);
        let top = scaled(s.rows[i].h, zoom, 11.0 * k) - d.top as f32;
        // powiększone litery drugiego głosu rosną w lewo, bo dosunięte są do prawej
        let grown = if s.right(i) { d.face.w as f32 * (1.0 - 1.0 / zoom) } else { 0.0 };
        let left = s.text_x(i) - grown;
        let tile = |img, x: f32, y: f32, w: f32, h: f32| RailTile { img, x: x / k, y: y / k, w: w / k, h: h / k };
        if state == State::Next || state == State::Active {
            let (g, pad) = s.glow(d.lit(), &s.halo(state == State::Next));
            let up = GLOW_SHRINK as f32;
            let t = tile(image(&g), left - pad, top - pad, g.w as f32 * up, g.h as f32 * up);
            *(if state == State::Next { &mut row.soft } else { &mut row.full }) = t;
        }
        let haze = s.haze(i);
        if haze > 0.0 {
            let (t, pad) = hazy(&d.face, haze, 1);
            let (w, h) = (t.w as f32, t.h as f32);
            row.second = !row.second;
            *(if row.second { &mut row.b } else { &mut row.a }) = tile(image(&t), left - pad, top - pad, w, h);
            return;
        }
        let (w, h) = (d.face.w as f32, d.face.h as f32);
        let timing = s.rows[i].timing.as_ref().filter(|_| !d.fills.is_empty());
        let img = match timing {
            Some(t) => {
                let span = s.span(t, &d.fills);
                let parts = d.fills.iter().map(|f| Part { lit: lit(s, &f.tile), y: f.y as i32 + d.top, rows: s.sweep(t, f, span) });
                let parts = parts.collect();
                let live = Live { i, base: d.face, parts, feather: s.feather(), start: t.start, span, clock: s.clock };
                let img = image(&live.frame());
                *self.live.borrow_mut() = Some(live);
                img
            }
            None => image(&d.face),
        };
        row.second = !row.second;
        *(if row.second { &mut row.b } else { &mut row.a }) = tile(img, left, top, w, h);
    }

    /// Timer rusza tylko na czas śpiewania i sam staje, gdy wiersz jest pełny albo utwór stoi.
    fn sing(&self) {
        let Some(weak) = self.live.borrow().as_ref().map(|_| Rc::downgrade(&self.timer)) else {
            return self.timer.stop();
        };
        let (live, model) = (Rc::clone(&self.live), Rc::clone(&self.model));
        self.timer.start(TimerMode::Repeated, FRAME, move || {
            let live = live.borrow();
            if let Some(l) = live.as_ref() {
                if let Some(mut row) = model.row_data(l.i) {
                    let t = if row.second { &mut row.b } else { &mut row.a };
                    t.img = image(&l.frame());
                    model.set_row_data(l.i, row);
                }
            }
            if live.as_ref().is_none_or(Live::done) {
                if let Some(t) = weak.upgrade() {
                    t.stop();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_light_up_to_the_edge_and_fade_over_the_feather() {
        let mut dst = Tile { px: vec![0xff00_0000; 10], w: 10, h: 1 };
        let lit = Tile { px: vec![0xffff_ffff; 10], w: 10, h: 1 };
        reveal(&mut dst, &lit, 0, (0.0, 1.0), 6.0, 4.0);
        let light: Vec<u32> = dst.px.iter().map(|p| p & 255).collect();
        assert!(light[..3].iter().all(|l| *l >= 254), "{light:?}");
        assert!(light[2..7].windows(2).all(|p| p[0] >= p[1]), "{light:?}");
        assert_eq!(light[6..], [0; 4]);
    }
}
