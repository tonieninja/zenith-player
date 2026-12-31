use crate::graphics::layers::motion::{Anim, Ease, Step};
use crate::graphics::layers::windows::{Compositor, Node};
use crate::graphics::text_painter::Tile;
use crate::lyrics::karaoke::{self, Timing};
use crate::lyrics::line_layout::*;
use crate::lyrics::view::Verse;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};
pub use windows::core::Result;
use windows::Win32::Foundation::HWND;

const SWAP_SECS: f64 = 0.24;
const FEATHER_SLICES: usize = 8;
const SPARE: usize = 12;
const SUNG: usize = 6;
const CLOSE_AFTER: Duration = Duration::from_millis(600);
const PIECE: Duration = Duration::from_millis(1);

struct WipeRow {
    slider: Node,
    slices: Vec<(Node, Node, Vec<Node>)>,
    frames: Vec<(f64, f32)>,
    x: f32,
    left: f32,
    top: f32,
    w: f32,
    feather: f32,
}

struct Lift {
    group: Node,
    halo: Node,
    center: (f32, f32),
    swell: karaoke::Swell,
    grow: f32,
}

struct Wipe {
    rows: Vec<WipeRow>,
    lifts: Vec<Lift>,
    _sources: Vec<Node>,
    start: f64,
    span: f64,
}

struct Making {
    rows: std::vec::IntoIter<(usize, Sweep)>,
    now: Option<Band>,
    fill: Option<(usize, Tile)>,
    span: f64,
    out: Vec<WipeRow>,
    lifts: Vec<Lift>,
    cuts: Vec<[f32; 4]>,
    sources: Vec<Node>,
}

struct Band {
    fill: usize,
    row: karaoke::Row,
    frames: Vec<(f64, f32)>,
    text: Node,
    glow: Node,
    pad: f32,
    above: f32,
    full: f32,
    jobs: VecDeque<Job>,
}

enum Job {
    Whole,
    Window(f32, f32, Option<karaoke::Swell>),
    Glow,
}

struct Ready {
    i: usize,
    state: State,
    d: Rc<Drawn>,
    made: Option<(Fresh, Option<Making>)>,
}

struct Change {
    from: f32,
    shift: f32,
    near: Vec<usize>,
    fresh: Vec<Fresh>,
}

struct Face {
    body: Node,
    text: Node,
    wipe: Option<Wipe>,
    at: (f32, f32),
    w: f32,
}

struct Shown {
    group: Node,
    face: Face,
    old: Option<(Face, Instant)>,
    soft: Option<(Node, Anim)>,
    full: Option<(Node, Anim)>,
    opacity: Anim,
    y: Anim,
    h: f32,
    scale: Anim,
    haze: f32,
    sharp: Option<Rc<Drawn>>,
    drawn: State,
}

#[derive(Default)]
struct Fresh {
    group: Option<Node>,
    face: Option<Face>,
    glow: Option<Node>,
    sharp: Option<Rc<Drawn>>,
}

struct Wants {
    face: bool,
    glow: bool,
    kept: Option<Rc<Drawn>>,
}

pub struct Rail {
    comp: Rc<Compositor>,
    owner: HWND,
    view: Node,
    track: Node,
    sheet: Sheet<Shown>,
    pub waits: bool,
    pub late: bool,
    ready: Option<Ready>,
    change: Option<Change>,
    pub was: Option<Box<Rail>>,
}

pub fn flush() {
    crate::graphics::layers::windows::existing().map(|c| c.commit());
}

fn close(mut rows: Vec<Shown>) {
    match rows.pop() {
        Some(_) => crate::lyrics::view::between_frames(move || close(rows)),
        None => flush(),
    }
}

fn frame(comp: &Compositor, view: &Node, [x, y, w, h]: [f32; 4], scale: f32) -> Result<()> {
    view.place(x, y)?;
    let side = 32.0 * scale;
    comp.clip(view, -side, 0.0, w + 2.0 * side, h)
}

impl Drop for Rail {
    fn drop(&mut self) {
        let rows = self.rows();
        slint::Timer::single_shot(CLOSE_AFTER, move || close(rows));
    }
}

impl Rail {
    pub fn open(w: &crate::ui::AppWindow, rect: [f32; 4], scale: f32, style: Style) -> Result<Self> {
        let owner = crate::window::native_frame::hwnd_of(w)
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_HANDLE))?;
        Self::new(crate::graphics::layers::windows::shared(owner)?, owner, rect, scale, style)
    }

    pub fn new(
        comp: Rc<Compositor>,
        owner: HWND,
        rect: [f32; 4],
        scale: f32,
        style: Style,
    ) -> Result<Self> {
        let [_, _, w, h] = rect;
        let view = comp.front()?;
        frame(&comp, &view, rect, scale)?;
        let track = comp.group(Some(&view))?;
        let sheet = Sheet::new(w, h, scale, style, false)
            .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
        Ok(Rail { comp, owner, view, track, sheet, waits: false, late: false, ready: None, change: None, was: None })
    }

    pub fn shift(&mut self, rect: [f32; 4]) -> Result<()> {
        for r in [Some(&*self), self.was.as_deref()].into_iter().flatten() {
            frame(&r.comp, &r.view, rect, r.sheet.scale)?;
        }
        self.comp.commit()
    }

    pub fn same_ink(&self, style: &Style) -> bool {
        (self.sheet.style.text, self.sheet.style.ink) == (style.text, style.ink)
    }

    fn glow_layer(&self, group: &Node, tile: &Tile, soft: bool, x: f32, y: f32) -> Result<Node> {
        let (g, pad) = self.sheet.glow(tile, &self.sheet.halo(soft));
        let mut node = self.comp.layer(self.owner, Some(group), &g.px, g.w, g.h)?;
        self.comp.scale_fixed(&mut node, GLOW_SHRINK as f32)?;
        node.place(x - pad, y - pad)?;
        node.set_opacity(0.0)?;
        Ok(node)
    }

    pub fn set_lines(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) -> Result<()> {
        self.sheet.fill(lines, timing, idx);
        let to = -self.sheet.scroll.to();
        self.track.place(0.0, -to)?;
        self.sync(to, 0.0)?;
        self.comp.commit()
    }

    pub fn lay(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) -> Result<()> {
        self.sheet.lay(lines, timing, idx);
        self.waits = true;
        self.view.set_opacity(0.0)
    }

    pub fn draw_next(&mut self) -> Result<bool> {
        if let Some(mut c) = self.change.take() {
            if self.prepare(&mut c, PIECE)? {
                self.change = Some(c);
            } else {
                self.apply(c)?;
            }
            return Ok(true);
        }
        let waits = self.waits;
        if waits && !self.sheet.measured() {
            self.sheet.measure_next(PIECE);
            self.track.place(0.0, self.sheet.scroll.to())?;
            return Ok(true);
        }
        let near = self.sheet.near(-self.sheet.scroll.now());
        let old = |sheet: &Sheet<Shown>, i: usize| {
            let stale = |s: &Shown| waits && (s.drawn != sheet.rows[i].state || s.haze != sheet.haze(i));
            sheet.rows[i].shown.as_ref().is_none_or(stale)
        };
        if let Some(i) = near.iter().copied().find(|&i| old(&self.sheet, i)) {
            let state = self.sheet.rows[i].state;
            let sung = state == State::Active;
            if self.ready.as_ref().is_none_or(|r| (r.i, r.state) != (i, state)) {
                let d = Rc::new(self.sheet.draw(i, state, sung && self.sheet.wipes(i)));
                self.ready = Some(Ready { i, state, d, made: None });
                return Ok(true);
            }
            if sung && self.comp.stock(self.owner, SUNG)? {
                return Ok(true);
            }
            let Some(mut r) = self.ready.take() else { return Ok(true) };
            let new = if waits && sung && self.sheet.wipes(i) {
                let t = Instant::now();
                while self.sung_step(&mut r)? {
                    if t.elapsed() > PIECE {
                        self.ready = Some(r);
                        return Ok(true);
                    }
                }
                self.sheet.rows[i].shown = None;
                r.made.map(|m| m.0).unwrap_or_default()
            } else {
                self.sheet.rows[i].shown = None;
                self.draw_new(i, Some(r.d))?
            };
            self.show(i, new, 0.0, 0.0)?;
            self.comp.commit()?;
            return Ok(true);
        }
        if !waits {
            let from = self.sheet.hover.or(self.sheet.idx).unwrap_or(0);
            let hazed = |&i: &usize| self.sheet.rows[i].shown.as_ref().is_some_and(|s| s.haze != self.sheet.haze(i));
            let Some(i) = near.into_iter().filter(hazed).min_by_key(|i| i.abs_diff(from)) else {
                return self.comp.stock(self.owner, SPARE);
            };
            let new = self.draw_new(i, None)?;
            self.show(i, new, 0.0, 0.0)?;
            self.comp.commit()?;
            return Ok(true);
        }
        self.waits = false;
        self.sync(-self.sheet.scroll.to(), 0.0)?;
        match self.was.take() {
            Some(_) => self.view.set_opacity(1.0)?,
            None => {
                let step = Step { at: 0.0, secs: 0.3, from: 0.0, to: 1.0, ease: Ease::Linear };
                self.view.fade(&self.comp.motion(&[step])?)?;
            }
        }
        self.comp.commit()?;
        slint::Timer::single_shot(CLOSE_AFTER, crate::lyrics::view::draw_rest);
        Ok(false)
    }

    pub fn leave(mut self) -> Result<()> {
        const OUT: f64 = 0.18;
        if self.waits {
            return self.was.take().map_or(Ok(()), |r| r.leave());
        }
        self.view.fade(&self.comp.motion(&[Step { at: 0.0, secs: OUT, from: 1.0, to: 0.0, ease: Ease::Linear }])?)?;
        self.comp.commit()?;
        slint::Timer::single_shot(Duration::from_secs_f64(OUT + 0.02), move || {
            let rows = self.rows();
            drop(self);
            flush();
            close(rows);
        });
        Ok(())
    }

    fn rows(&mut self) -> Vec<Shown> {
        self.sheet.rows.iter_mut().filter_map(|r| r.shown.take()).collect()
    }

    pub fn hover(&mut self, y: Option<f32>) -> Result<()> {
        if self.change.is_some() {
            return Ok(());
        }
        let row = y.and_then(|y| self.sheet.row_at(y));
        if row == self.sheet.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.sheet.hover, row);
        self.late |= self.sheet.style.haze && old.is_some() != row.is_some();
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

    pub fn scroll_by(&mut self, dy: f32) -> Result<()> {
        self.finish()?;
        self.sheet.away = Some(Instant::now());
        let to = self.sheet.wheel_to(dy);
        let from = -self.sheet.scroll.now();
        if let Some(step) = self.sheet.scroll.go(-to, 0.0, WHEEL_SECS) {
            self.track.move_y(&self.comp.motion(&[step])?)?;
        }
        self.sync(from, 0.0)?;
        self.comp.commit()
    }

    pub fn follow(&mut self) {
        self.sheet.away = None;
    }

    pub fn set_active(&mut self, idx: Option<usize>) -> Result<()> {
        if idx == self.sheet.idx {
            return Ok(());
        }
        self.finish()?;
        let shift = self.sheet.activate(idx);
        let to = -self.sheet.scroll.to();
        if self.waits {
            self.track.place(0.0, -to)?;
            return self.comp.commit();
        }
        self.tidy();
        let from = to - shift;
        let mut near = self.in_view(self.sheet.reach(from), from);
        near.sort_by_key(|&i| self.sheet.rows[i].state == State::Active);
        self.ready = None;
        self.change = Some(Change { from, shift, near, fresh: Vec::new() });
        self.late = true;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<()> {
        let Some(mut c) = self.change.take() else { return Ok(()) };
        self.prepare(&mut c, Duration::MAX)?;
        self.apply(c)
    }

    fn prepare(&mut self, c: &mut Change, most: Duration) -> Result<bool> {
        let t = Instant::now();
        while let Some(&i) = c.near.get(c.fresh.len()) {
            if t.elapsed() > most {
                return Ok(true);
            }
            c.fresh.extend(self.piece(i)?);
        }
        Ok(false)
    }

    fn piece(&mut self, i: usize) -> Result<Option<Fresh>> {
        let state = self.sheet.rows[i].state;
        let karaoke = state == State::Active && self.sheet.wipes(i);
        let Some(mut r) = self.ready.take() else {
            let Some(wants) = self.wants(i) else { return Ok(Some(Fresh::default())) };
            let d = wants.kept.unwrap_or_else(|| Rc::new(self.sheet.draw(i, state, karaoke)));
            self.ready = Some(Ready { i, state, d, made: None });
            return Ok(None);
        };
        if !karaoke {
            return self.draw_new(i, Some(r.d)).map(Some);
        }
        if self.sung_step(&mut r)? {
            self.ready = Some(r);
            return Ok(None);
        }
        Ok(r.made.map(|m| m.0))
    }

    fn apply(&mut self, c: Change) -> Result<()> {
        self.sheet.near(c.from);
        self.track.place(0.0, self.sheet.scroll.to())?;
        self.show_all(&c.near, c.fresh, c.shift)?;
        self.comp.commit()
    }

    fn show_all(&mut self, near: &[usize], fresh: Vec<Fresh>, shift: f32) -> Result<()> {
        for (&i, new) in near.iter().zip(fresh) {
            let wait = if shift == 0.0 { 0.0 } else { wave_wait(i, self.sheet.idx, shift > 0.0) };
            self.show(i, new, shift, wait)?;
        }
        Ok(())
    }

    fn in_view(&mut self, mut near: Vec<usize>, from: f32) -> Vec<usize> {
        let all = near.len();
        near.retain(|&i| self.sheet.rows[i].shown.is_some() || self.sheet.seen(i, from));
        self.late |= near.len() < all;
        near
    }

    fn tidy(&mut self) -> bool {
        let now = Instant::now();
        let mut any = false;
        for sh in self.sheet.rows.iter_mut().filter_map(|r| r.shown.as_mut()) {
            any |= sh.old.take_if(|(_, gone)| now > *gone).is_some();
            for glow in [&mut sh.soft, &mut sh.full] {
                any |= glow.take_if(|(_, a)| a.out()).is_some();
            }
        }
        any
    }

    fn sync(&mut self, from: f32, shift: f32) -> Result<()> {
        if self.waits {
            return Ok(());
        }
        let near = self.sheet.near(from);
        let near = self.in_view(near, from);
        self.tidy();
        let fresh = near.iter().map(|&i| self.draw_new(i, None)).collect::<Result<Vec<_>>>()?;
        self.show_all(&near, fresh, shift)
    }

    pub fn set_clock(&mut self, pos: f64, rate: f64) -> Result<()> {
        if self.change.is_none() && self.tidy() {
            self.comp.commit()?;
        }
        if !self.sheet.retime(pos, rate) {
            return Ok(());
        }
        self.finish()?;
        let Some(i) = self.sheet.idx else { return Ok(()) };
        let face = |r: &mut Self| r.sheet.rows.get_mut(i)?.shown.as_mut().map(|s| s.face.wipe.take());
        let Some(mut wipe) = face(self).flatten() else { return Ok(()) };
        let done = self.issue(&mut wipe);
        if let Some(sh) = self.sheet.rows[i].shown.as_mut() {
            sh.face.wipe = Some(wipe);
        }
        done?;
        self.comp.commit()
    }

    fn sung_step(&self, r: &mut Ready) -> Result<bool> {
        let sh = self.sheet.rows[r.i].shown.as_ref().filter(|_| !self.waits);
        let Some((new, making)) = &mut r.made else {
            let made = match sh {
                None => Some(self.new_group()?),
                Some(_) => None,
            };
            let group = made.as_ref().or(sh.map(|sh| &sh.group)).expect("nowa albo pokazana");
            let face = self.bare_face(r.i, group, sh.map(|sh| &sh.face), &r.d)?;
            let new = Fresh { group: made, face: Some(face), glow: None, sharp: None };
            r.made = Some((new, self.start_wipe(r.i, &r.d)));
            return Ok(true);
        };
        let (Some(group), Some(face)) = (new.group.as_ref().or(sh.map(|sh| &sh.group)), &mut new.face) else {
            return Ok(false);
        };
        if new.glow.is_none() {
            let (x, top) = (self.sheet.text_x(r.i), 11.0 * self.sheet.scale - r.d.top as f32);
            new.glow = Some(self.glow_layer(group, r.d.lit(), false, x, top)?);
            return Ok(true);
        }
        if let Some(mut m) = making.take() {
            if self.wipe_step(r.i, &mut m, &face.body, &face.text, &r.d)? {
                *making = Some(m);
                return Ok(true);
            }
            face.wipe = Some(self.end_wipe(r.i, m, &face.body, &face.text, &r.d)?);
        }
        Ok(false)
    }

    fn new_group(&self) -> Result<Node> {
        let group = self.comp.group(Some(&self.track))?;
        group.set_opacity(0.0)?;
        Ok(group)
    }

    fn start_wipe(&self, i: usize, d: &Drawn) -> Option<Making> {
        let timing = self.sheet.rows[i].timing.as_ref().filter(|_| !d.fills.is_empty())?;
        let span = self.sheet.span(timing, &d.fills);
        let fills = d.fills.iter().enumerate();
        let rows: Vec<_> =
            fills.flat_map(|(n, f)| self.sheet.sweep(timing, f, span).into_iter().map(move |r| (n, r))).collect();
        Some(Making {
            rows: rows.into_iter(),
            now: None,
            fill: None,
            span,
            out: Vec::new(),
            lifts: Vec::new(),
            cuts: Vec::new(),
            sources: Vec::with_capacity(d.fills.len() * 2),
        })
    }

    fn wipe_step(&self, i: usize, m: &mut Making, group: &Node, over: &Node, d: &Drawn) -> Result<bool> {
        let s = self.sheet.scale;
        let x0 = self.sheet.text_x(i);
        let [ir, ig, ib] = self.sheet.style.ink;
        let dim = if self.sheet.style.glows { 1.0 } else { 0.0 };
        let Some(band) = &mut m.now else {
            let Some((n, (r, frames))) = m.rows.next() else { return Ok(false) };
            let Some(timing) = self.sheet.rows[i].timing.as_ref() else { return Ok(false) };
            let f = &d.fills[n];
            let fill = match m.fill.take() {
                Some((of, fill)) if of == n => fill,
                _ => self.sheet.shadowed(&f.tile),
            };
            let cut = [0.0, r.y0, fill.w as f32, r.y1];
            let above = r.y0.clamp(0.0, fill.h as f32);
            let letters = fill.crop(cut);
            let (glow, pad) = self.sheet.glow(&f.tile.crop(cut), &[(11.0, [ir, ig, ib, 0.28 * dim])]);
            let text = self.comp.layer(self.owner, Some(group), &letters.px, letters.w, letters.h)?;
            text.set_opacity(0.0)?;
            let glow = self.comp.layer(self.owner, Some(group), &glow.px, glow.w, glow.h)?;
            glow.set_opacity(0.0)?;
            let full = r.w + pad + self.sheet.feather();
            let swells = self.sheet.swells(timing, f, &r);
            let mut jobs = VecDeque::new();
            if swells.is_empty() {
                jobs.push_back(Job::Whole);
            } else {
                let mut from = -full;
                for sw in swells {
                    jobs.push_back(Job::Window(from, sw.x0, None));
                    from = sw.x1;
                    jobs.push_back(Job::Window(sw.x0, sw.x1, Some(sw)));
                }
                jobs.push_back(Job::Window(from, r.x + r.w + full, None));
                jobs.retain(|j| !matches!(j, Job::Window(x0, x1, _) if x1 <= x0));
                jobs.push_back(Job::Glow);
            }
            m.fill = Some((n, fill));
            m.now = Some(Band { fill: n, row: r, frames, text, glow, pad, above, full, jobs });
            return Ok(true);
        };
        let (f, r) = (&d.fills[band.fill], band.row);
        let (left, top) = (x0, 11.0 * s + f.y);
        match band.jobs.pop_front() {
            None => {
                if let Some(b) = m.now.take() {
                    m.sources.extend([b.text, b.glow]);
                }
            }
            Some(Job::Whole) => {
                m.out.push(self.sweep_row(band, self.comp.group_over(group, over)?, left, top, true, true)?);
            }
            Some(Job::Glow) => {
                m.out.push(self.sweep_row(band, self.comp.group_over(group, over)?, left, top, true, false)?);
            }
            Some(Job::Window(wx0, wx1, swell)) => {
                let pivot = self.comp.group_over(group, over)?;
                pivot.place(left, top)?;
                let window = self.comp.group(Some(&pivot))?;
                self.comp.clip(&window, wx0, r.y0, wx1 - wx0, r.y1 - r.y0)?;
                m.out.push(self.sweep_row(band, self.comp.group(Some(&window))?, 0.0, 0.0, false, true)?);
                if let Some(swell) = swell {
                    let (y0, y1) = (r.y0.clamp(0.0, f.tile.h as f32), r.y1.clamp(0.0, f.tile.h as f32));
                    let dy = f.y + d.top as f32;
                    m.cuts.push([wx0, y0 + dy, wx1, y1 + dy]);
                    let base = self.comp.group(Some(&pivot))?;
                    self.comp.clip(&base, wx0, y0, wx1 - wx0, y1 - y0)?;
                    let letters = self.comp.alias(&base, over, None)?;
                    letters.place(0.0, -dy)?;
                    let syllable = f.tile.crop([wx0, y0, wx1, y1]);
                    let light = [(18.0, [ir, ig, ib, 0.3 * dim]), (8.0, [ir, ig, ib, 0.35 * dim])];
                    let (halo, pad) = self.sheet.glow(&syllable, &light);
                    let mut halo = self.comp.layer(self.owner, Some(&pivot), &halo.px, halo.w, halo.h)?;
                    self.comp.scale_fixed(&mut halo, GLOW_SHRINK as f32)?;
                    halo.place(wx0 - pad, y0 - pad)?;
                    halo.set_opacity(0.0)?;
                    m.sources.extend([base, letters]);
                    let center = ((wx0 + wx1) / 2.0, (y0 + y1) / 2.0);
                    let grow = karaoke::lift(wx1 - wx0, self.sheet.style.font * s);
                    m.lifts.push(Lift { group: pivot, halo, center, swell, grow });
                } else {
                    m.sources.push(pivot);
                }
                m.sources.push(window);
            }
        }
        Ok(true)
    }

    fn sweep_row(&self, b: &Band, slider: Node, left: f32, top: f32, glow: bool, text: bool) -> Result<WipeRow> {
        let (r, feather, n) = (b.row, self.sheet.feather(), FEATHER_SLICES as f32);
        slider.place(left + r.x, top)?;
        let mut slices = Vec::with_capacity(FEATHER_SLICES + 1);
        for k in 0..=FEATHER_SLICES {
            let (x0, x1, o) = match k {
                0 => (-b.full, -feather, 1.0),
                _ => {
                    let j = (k - 1) as f32;
                    let at = |q: f32| -feather + feather * q / n;
                    (at(j), at(j + 1.0), 1.0 - (j + 0.5) / n)
                }
            };
            let slice = self.comp.group(Some(&slider))?;
            self.comp.clip(&slice, x0, r.y0 - b.pad, x1 - x0, r.y1 - r.y0 + 2.0 * b.pad)?;
            let content = self.comp.group(Some(&slice))?;
            let mut shown = Vec::with_capacity(2);
            if text {
                let t = self.comp.alias(&content, &b.text, None)?;
                t.place(0.0, b.above)?;
                t.set_opacity(o)?;
                shown.push(t);
            }
            if glow {
                let mut g = self.comp.alias(&content, &b.glow, None)?;
                self.comp.scale_fixed(&mut g, GLOW_SHRINK as f32)?;
                g.place(-b.pad, b.above - b.pad)?;
                g.set_opacity(o)?;
                shown.push(g);
            }
            slices.push((slice, content, shown));
        }
        Ok(WipeRow { slider, slices, frames: b.frames.clone(), x: r.x, left, top, w: r.w, feather })
    }

    fn end_wipe(&self, i: usize, mut m: Making, group: &Node, over: &Node, d: &Drawn) -> Result<Wipe> {
        if !m.cuts.is_empty() {
            over.set_opacity(0.0)?;
            let at = 11.0 * self.sheet.scale - d.top as f32;
            for [ax, ay, bx, by] in karaoke::outside(&m.cuts, d.face.w as f32, d.face.h as f32) {
                let part = self.comp.group_over(group, over)?;
                part.place(self.sheet.text_x(i), at)?;
                self.comp.clip(&part, ax, ay, bx - ax, by - ay)?;
                m.sources.push(self.comp.alias(&part, over, None)?);
                m.sources.push(part);
            }
        }
        let start = self.sheet.rows[i].timing.as_ref().map_or(0.0, |t| t.start);
        let mut wipe = Wipe { rows: m.out, lifts: m.lifts, _sources: m.sources, start, span: m.span };
        self.issue(&mut wipe)?;
        Ok(wipe)
    }

    fn issue(&self, wipe: &mut Wipe) -> Result<()> {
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
            for (_, content, _) in &r.slices {
                match &b {
                    Some(anim) => content.move_x(anim)?,
                    None => content.place(b_now, 0.0)?,
                }
            }
        }
        for l in &mut wipe.lifts {
            for grow in [true, false] {
                let value = |p: f32| if grow { 1.0 + l.grow * p } else { p };
                let (now, moving) = karaoke::curve(&l.swell.frames, l.swell.span, pos, rate, value);
                let anim = match moving {
                    Some((parts, at, end)) => self.comp.curve(&parts, at, end)?,
                    None => self.comp.motion(&[Step { at: 0.0, secs: 0.0, from: now, to: now, ease: Ease::Linear }])?,
                };
                match grow {
                    true => self.comp.scale(&mut l.group, l.center.0, l.center.1, &anim)?,
                    false => l.halo.fade(&anim)?,
                }
            }
        }
        Ok(())
    }

    fn make_face(&self, i: usize, group: &Node, under: Option<&Face>, d: &Drawn) -> Result<Face> {
        let mut face = self.bare_face(i, group, under, d)?;
        if let Some(mut m) = self.start_wipe(i, d) {
            while self.wipe_step(i, &mut m, &face.body, &face.text, d)? {}
            face.wipe = Some(self.end_wipe(i, m, &face.body, &face.text, d)?);
        }
        Ok(face)
    }

    fn bare_face(&self, i: usize, group: &Node, under: Option<&Face>, d: &Drawn) -> Result<Face> {
        let haze = self.sheet.haze(i);
        let body = match under {
            Some(f) => self.comp.group_over(group, &f.body)?,
            None => self.comp.group(Some(group))?,
        };
        if under.is_some() {
            body.set_opacity(0.0)?;
        }
        let at = (self.sheet.text_x(i), 11.0 * self.sheet.scale - d.top as f32);
        let f = if haze >= 2.5 { 2 } else { 1 };
        let soft = (haze > 0.0).then(|| hazy(&d.face, haze, f));
        let (t, pad) = soft.as_ref().map_or((&d.face, 0.0), |(t, pad)| (t, *pad));
        let mut text = self.comp.layer(self.owner, Some(&body), &t.px, t.w, t.h)?;
        if f > 1 {
            self.comp.scale_fixed(&mut text, f as f32)?;
        }
        text.place(at.0 - pad, at.1 - pad)?;
        Ok(Face { body, text, wipe: None, at, w: d.face.w as f32 })
    }

    fn wants(&self, i: usize) -> Option<Wants> {
        let state = self.sheet.rows[i].state;
        let karaoke = state == State::Active && self.sheet.wipes(i);
        let sh = self.sheet.rows[i].shown.as_ref();
        let hazed = sh.is_some_and(|sh| sh.haze != self.sheet.haze(i));
        if !hazed && sh.is_some_and(|sh| sh.drawn == state) {
            return None;
        }
        let boost = self.sheet.style.boost;
        let look = face_look(state, boost);
        let face =
            karaoke || hazed || sh.is_none_or(|sh| sh.face.wipe.is_some() || face_look(sh.drawn, boost) != look);
        let (soft, full) = (state == State::Next, state == State::Active);
        let glow = full || soft && sh.is_none_or(|sh| sh.soft.is_none());
        let kept = sh.filter(|sh| !karaoke && face_look(sh.drawn, boost) == look).and_then(|sh| sh.sharp.clone());
        (face || glow).then_some(Wants { face, glow, kept })
    }

    fn draw_new(&self, i: usize, ready: Option<Rc<Drawn>>) -> Result<Fresh> {
        let Some(wants) = self.wants(i) else { return Ok(Fresh::default()) };
        let state = self.sheet.rows[i].state;
        let karaoke = state == State::Active && self.sheet.wipes(i);
        let sh = self.sheet.rows[i].shown.as_ref();
        let d = wants.kept.or(ready).unwrap_or_else(|| Rc::new(self.sheet.draw(i, state, karaoke)));
        let made = match sh {
            None => Some(self.new_group()?),
            Some(_) => None,
        };
        let group = made.as_ref().or(sh.map(|sh| &sh.group)).expect("nowa albo pokazana");
        let face = match wants.face {
            true => Some(self.make_face(i, group, sh.map(|sh| &sh.face), &d)?),
            false => None,
        };
        let (x, top) = (self.sheet.text_x(i), 11.0 * self.sheet.scale - d.top as f32);
        let glow = match wants.glow {
            true => Some(self.glow_layer(group, d.lit(), state == State::Next, x, top)?),
            false => None,
        };
        let sharp = (self.sheet.style.haze && !karaoke).then_some(d);
        Ok(Fresh { group: made, face, glow, sharp })
    }

    fn show(&mut self, i: usize, new: Fresh, shift: f32, wait: f64) -> Result<()> {
        let (state, y, h) = (self.sheet.rows[i].state, self.sheet.rows[i].y, self.sheet.rows[i].h);
        let look = state.look(self.sheet.style.boost);
        let y = y + look.dy * self.sheet.scale;
        let right = self.sheet.right(i);
        let origin = if right { self.sheet.w } else { 0.0 };
        let opacity = self.sheet.opacity(i, state);
        let comp = Rc::clone(&self.comp);
        let haze = self.sheet.haze(i);
        if let Fresh { group: Some(mut group), face: Some(face), glow, sharp } = new {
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
                haze,
                sharp,
                drawn: state,
            });
            return Ok(());
        }
        let old_look = self.sheet.rows[i].shown.as_ref().map(|sh| sh.drawn.look(self.sheet.style.boost));
        let pads = [true, false].map(|soft| self.sheet.glow_pad(&self.sheet.halo(soft)));
        let sh = self.sheet.rows[i].shown.as_mut().expect("nowy obsłużony wyżej");
        let (mut from_y, mut from_scale) = (sh.y.now() + shift, sh.scale.now());
        let swapped = new.face.is_some();
        if let Some(face) = new.face {
            let k = look.size / old_look.map_or(look.size, |l| l.size);
            let line = face.at.1;
            from_y += scaled(sh.h, from_scale, line) - scaled(h, from_scale / k, line);
            from_scale /= k;
            let mut old = std::mem::replace(&mut sh.face, face);
            comp.scale_fixed(&mut old.body, k)?;
            let x = if right { old.at.0 + old.w } else { old.at.0 };
            old.body.place(x * (1.0 - k), old.at.1 * (1.0 - k))?;
            let size = look.size;
            let home = if size < 1.0 { old.at } else { sh.face.at };
            for (slot, pad) in [&mut sh.soft, &mut sh.full].into_iter().zip(pads) {
                if let Some((node, _)) = slot {
                    comp.scale_fixed(node, GLOW_SHRINK as f32 * size)?;
                    node.place(x + (home.0 - pad - x) * size, home.1 - pad * size)?;
                }
            }
            let swap = |at, from, to| [Step { at, secs: SWAP_SECS, from, to, ease: Ease::Linear }];
            sh.face.body.fade(&comp.motion(&swap(wait, 0.0, 1.0))?)?;
            old.body.fade(&comp.motion(&swap(wait + SWAP_SECS * 0.6, 1.0, 0.0))?)?;
            let gone = Duration::from_secs_f64(wait + SWAP_SECS * 1.6 + 0.1);
            sh.old = Some((old, Instant::now() + gone));
            (sh.haze, sh.sharp) = (haze, new.sharp);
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

    pub fn extent(&self) -> (f32, f32) {
        if let Some(was) = &self.was {
            return was.extent();
        }
        self.sheet.extent()
    }

    pub fn row_at(&self, y: f32) -> Option<usize> {
        self.sheet.row_at(y)
    }
}
