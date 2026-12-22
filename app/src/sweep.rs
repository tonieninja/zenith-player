// Wypełnienie linii w nakładce, na drugim ekranie i w mini na warstwach kompozytora: okno maluje linię raz,
// a do następnej proces śpi.
use crate::karaoke::{self, Mark, Timing};
use crate::layers::windows::{Compositor, Node, RightClip};
use slint::{Timer, TimerMode};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::E_FAIL;
use zenith_player_lib as zp;

/// Po takim bezruchu linia już nie wjeżdża, więc jej obraz się nie zmieni.
const SETTLED: Duration = Duration::from_millis(150);

thread_local! {
    // system pozwala na jeden cel kompozytora na okno, a jego utworzenie trwa dłużej niż narysowanie linii
    static COMPS: RefCell<Vec<(isize, Rc<Compositor>)>> = const { RefCell::new(Vec::new()) };
}

/// Linia w oknie, px logiczne: lewy górny róg, szerokość pełnego wypełnienia rzędu, wysokość rzędu, liczba rzędów.
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub row: f32,
    pub rows: i32,
}

struct Row {
    clip: RightClip,
    frames: Vec<(f64, f32)>,
    _tile: Node,
}

/// Jasna kopia linii nad oknem, po kafelku na rząd, przycięta do zaśpiewanej części.
struct Sweep {
    comp: Rc<Compositor>,
    hwnd: isize,
    rows: Vec<Row>,
    w: f32,
    start: f64,
    span: f64,
    /// chwila, pozycja i tempo, od których liczą się animacje
    set: (Instant, f64, f64),
}

/// Zaśpiewana część linii (0–1) w sekundach od jej początku.
fn marks(timing: &Timing, len: usize, span: f64) -> Vec<Mark> {
    let mut out = vec![(0.0, 0.0)];
    out.extend(timing.words.iter().map(|w| (w.0, (w.1 as f32 / len.max(1) as f32).min(1.0))));
    out.push((span, 1.0));
    out
}

impl Sweep {
    /// `lit` pokazuje w oknie sam jasny tekst linii: z tego obrazu powstają kafelki.
    fn new(w: &slint::Window, s: &Spot, timing: &Timing, len: usize, lit: impl Fn(bool)) -> Result<Self> {
        let fail = |e: String| windows::core::Error::new(E_FAIL, e);
        let owner = crate::chrome::hwnd(w).ok_or_else(|| fail("no window".into()))?;
        let hwnd = owner.0 as isize;
        let known = COMPS.with(|c| c.borrow().iter().find(|c| c.0 == hwnd).map(|c| c.1.clone()));
        let comp = match known {
            Some(c) => c,
            None => {
                let c = Rc::new(Compositor::new(owner)?);
                COMPS.with(|all| all.borrow_mut().push((hwnd, c.clone())));
                c
            }
        };
        lit(true);
        i_slint_backend_winit::finish_frame();
        let shot = w.take_snapshot();
        lit(false);
        let shot = shot.map_err(|e| fail(e.to_string()))?;
        let (sw, sh, px) = (shot.width() as usize, shot.height() as usize, shot.as_slice());
        let scale = w.scale_factor();
        let at = |v: f32, max: usize| ((v * scale).round().max(0.0) as usize).min(max);
        let (x0, x1) = (at(s.x, sw), at(s.x + s.w, sw));
        let span = karaoke::span(timing.start, timing.end, &timing.words);
        let marks = marks(timing, len, span);
        let mut rows = Vec::new();
        for i in 0..s.rows.max(1) {
            let (y0, y1) = (at(s.y + s.row * i as f32, sh), at(s.y + s.row * (i + 1) as f32, sh));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let mut tile = Vec::with_capacity((x1 - x0) * (y1 - y0));
            for line in y0..y1 {
                tile.extend(px[line * sw + x0..line * sw + x1].iter().map(|p| {
                    let c = |v: u8| u32::from(v) * u32::from(p.a) / 255;
                    u32::from(p.a) << 24 | c(p.r) << 16 | c(p.g) << 8 | c(p.b)
                }));
            }
            let node = comp.layer(owner, None, &tile, (x1 - x0) as i32, (y1 - y0) as i32)?;
            node.place(x0 as f32, y0 as f32)?;
            let clip = comp.clip_right(&node, (y1 - y0) as f32)?;
            let part = 1.0 / s.rows.max(1) as f32;
            let frames = karaoke::row_frames(&marks, span, i as f32 * part, part);
            rows.push(Row { clip, frames, _tile: node });
        }
        let set = (Instant::now(), 0.0, 0.0);
        Ok(Self { comp, hwnd, rows, w: (x1 - x0) as f32, start: timing.start, span, set })
    }

    fn run(&mut self, t: f64, rate: f64) -> Result<()> {
        self.set = (Instant::now(), t, rate);
        for r in &self.rows {
            match karaoke::curve(&r.frames, self.span, t - self.start, rate, |p| p * self.w) {
                (_, Some((parts, at, end))) => r.clip.glide(&self.comp.curve(&parts, at, end)?)?,
                (now, None) => r.clip.set(now)?,
            }
        }
        Ok(())
    }

    /// Pauza, przewinięcie i zmiana tempa; bez nich animacja jedzie dalej sama.
    fn follow(&mut self, t: f64, rate: f64) {
        let (at, t0, r0) = self.set;
        if r0 != rate || (t0 + at.elapsed().as_secs_f64() * r0 - t).abs() > 0.03 {
            let _ = self.run(t, rate).and_then(|()| self.comp.commit());
        }
    }
}

impl Drop for Sweep {
    fn drop(&mut self) {
        self.rows.clear();
        let _ = self.comp.commit();
    }
}

/// Linie uniesione na warstwy w oknach jednego rodzaju.
#[derive(Default)]
pub struct Stage {
    up: RefCell<Vec<(&'static str, Sweep)>>,
    wait: Timer,
    broken: Cell<bool>,
}

impl Stage {
    /// Czy linię okna `kind` wypełnia kompozytor.
    pub fn has(&self, kind: &str) -> bool {
        self.up.borrow().iter().any(|(k, _)| *k == kind)
    }

    pub fn follow(&self, t: f64, rate: f64) {
        self.up.borrow_mut().iter_mut().for_each(|(_, s)| s.follow(t, rate));
    }

    /// Gdy linia stanie, `lift` pyta okna o jej miejsce; `again` liczy bezruch od nowa.
    pub fn settle(&self, again: bool, lift: fn()) {
        if !self.broken.get() && (again || !self.wait.running()) {
            self.wait.start(TimerMode::SingleShot, SETTLED, lift);
        }
    }

    pub fn raise(
        &self,
        kind: &'static str,
        w: &slint::Window,
        spot: &Spot,
        lines: &crate::lyricsview::MiniLines,
        lit: impl Fn(bool),
    ) -> bool {
        let Some((t, rate)) = crate::lyricsview::clock_of(lines) else { return false };
        // od prawej okno i tak rysuje inaczej, a stojąca albo pełna linia nic nie kosztuje
        let plain = i_slint_core::mirrored() || karaoke::rtl_first(&lines.cur);
        if plain || rate <= 0.0 || lines.cur.is_empty() || t >= lines.timing.end || self.has(kind) {
            return false;
        }
        let made = Sweep::new(w, spot, &lines.timing, lines.cur.encode_utf16().count(), lit)
            .and_then(|mut s| s.run(t, rate).map(|()| s));
        match made {
            Ok(s) => {
                // warstwa wchodzi razem z klatką, w której okno gasi swoje wypełnienie
                let comp = s.comp.clone();
                i_slint_backend_winit::after_frame(s.hwnd, move || {
                    let _ = comp.commit();
                });
                self.up.borrow_mut().push((kind, s));
                true
            }
            Err(e) => {
                zp::diag::warn(format!("[app] lyric layer: {e}"));
                self.broken.set(true);
                false
            }
        }
    }

    /// Wypełnianie wraca do okna; warstwa znika po klatce, która je narysuje.
    pub fn land(&self) {
        self.wait.stop();
        for (_, s) in self.up.take() {
            i_slint_backend_winit::after_frame(s.hwnd, move || drop(s));
        }
    }

    /// Okno się zamyka: bez czekania na klatkę, której już nie będzie.
    pub fn close(&self, kind: &str, w: &slint::Window) {
        self.up.borrow_mut().retain(|(k, _)| *k != kind);
        if let Some(h) = crate::chrome::hwnd(w) {
            COMPS.with(|c| c.borrow_mut().retain(|c| c.0 != h.0 as isize));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fill_in_step_with_the_drawn_line() {
        let words = Timing { start: 10.0, end: 14.0, words: vec![(0.0, 0), (1.0, 2), (3.0, 8)] };
        for t in [words.clone(), Timing { words: Vec::new(), ..words }] {
            let span = karaoke::span(t.start, t.end, &t.words);
            let marks = marks(&t, 10, span);
            // w chwilach słów oba rzędy razem dają tyle, ile maluje okno
            for s in [0.0, 1.0, 3.0, 4.0] {
                let sum: f32 = [0.0, 0.5]
                    .map(|at| karaoke::part_at(&karaoke::row_frames(&marks, span, at, 0.5), span, s) / 2.0)
                    .iter()
                    .sum();
                let want = crate::mini::fill_at(&t, 10, 10.0 + s);
                assert!((sum - want).abs() < 0.01, "{s}: {sum} zamiast {want}");
            }
        }
    }
}
