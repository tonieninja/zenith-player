// Tekst zsynchronizowany na warstwach DirectComposition: kafelki z `lyricsheet` ruszają się same, bo przewijanie,
// krycie, skalę i wypełnianie liczy DWM, więc między wierszami proces śpi.
use crate::karaoke::{self, Timing};
use crate::layers::motion::{Anim, Ease, Step};
use crate::layers::windows::{Compositor, Node};
use crate::lyricsheet::*;
use crate::lyricsview::Verse;
use crate::paint::Tile;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};
pub use windows::core::Result;
use windows::Win32::Foundation::HWND;

/// Stary krój liter znika pod nowym, zanim wiersz dojedzie na miejsce.
const SWAP_SECS: f64 = 0.24;
/// Miękka krawędź wypełnienia (0,9 em) z pasków o malejącym kryciu: przy 26 px po ~3 px.
const FEATHER_SLICES: usize = 8;
/// Tyle okien zużywa śpiewany wiersz, który łamie się na dwa i ma kilka długich sylab.
const SPARE: usize = 12;
/// A tyle zwykły: litery, wypełnienie z blaskiem, poświata i jedna albo dwie długie sylaby.
const SUNG: usize = 6;
/// Dopóki trwa przejście, zakładanie i zamykanie okien opóźniałoby jego klatki.
const CLOSE_AFTER: Duration = Duration::from_millis(600);
/// Praca na jeden obieg pętli: z ostatnim rozpoczętym kawałkiem mieści się obok klatki 200 Hz.
const PIECE: Duration = Duration::from_millis(1);

/// Wypełnienie jednego wiersza ekranu: suwak jedzie z krawędzią, a treść pasków cofa się o tyle samo, więc stoi.
struct WipeRow {
    slider: Node,
    /// (pasek z przycięciem i kryciem, treść przesuwana wstecz, poświata i litery)
    slices: Vec<(Node, Node, Vec<Node>)>,
    frames: Vec<(f64, f32)>,
    x: f32,
    /// lewy górny róg części w wierszu, px fizyczne
    left: f32,
    top: f32,
    w: f32,
    feather: f32,
}

/// Długa sylaba w ruchu: grupa rosnąca wokół środka i poświata pod literami.
struct Lift {
    group: Node,
    halo: Node,
    center: (f32, f32),
    swell: karaoke::Swell,
    grow: f32,
}

/// Wypełnienie aktywnego wiersza; źródła są niewidoczne, a ich piksele pokazują aliasy w paskach.
struct Wipe {
    rows: Vec<WipeRow>,
    lifts: Vec<Lift>,
    _sources: Vec<Node>,
    start: f64,
    span: f64,
}

/// Wypełnienie w budowie: całe naraz trzymało okno do 8 ms, dłużej niż klatkę.
struct Making {
    rows: std::vec::IntoIter<(usize, Sweep)>,
    now: Option<Band>,
    /// litery z cieniem i numer części, z której są
    fill: Option<(usize, Tile)>,
    span: f64,
    out: Vec<WipeRow>,
    lifts: Vec<Lift>,
    cuts: Vec<[f32; 4]>,
    sources: Vec<Node>,
}

/// Wiersz ekranu w budowie: jego źródła i to, co jeszcze z nich powstanie.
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

/// Litery wiersza, którego warstwy powstają w kolejnych obiegach pętli, i to, co z nich już stoi.
struct Ready {
    i: usize,
    state: State,
    d: Rc<Drawn>,
    made: Option<(Fresh, Option<Making>)>,
}

/// Zmiana wiersza w toku: jej warstwy powstają niewidoczne, w kolejnych obiegach pętli, a ekran zmienia się na końcu.
struct Change {
    from: f32,
    shift: f32,
    near: Vec<usize>,
    /// gotowe warstwy pierwszych wierszy z `near`
    fresh: Vec<Fresh>,
}

/// Litery wiersza w jednym kroju razem z ich wypełnieniem.
struct Face {
    body: Node,
    text: Node,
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
    /// rozmycie kroju (σ, px) i ostry rysunek, z którego powstaje następne bez rysowania liter od nowa
    haze: f32,
    sharp: Option<Rc<Drawn>>,
    drawn: State,
}

/// Świeżo narysowane warstwy wiersza; `group` tylko dla dotąd niepokazanego.
#[derive(Default)]
struct Fresh {
    group: Option<Node>,
    face: Option<Face>,
    glow: Option<Node>,
    sharp: Option<Rc<Drawn>>,
}

/// Czego brakuje wierszowi; `kept` to jego ostre litery, gdy mają już dobry krój.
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
    /// niewidoczna, dopóki `draw_next` nie narysuje jej wierszy
    pub waits: bool,
    /// wiersze zapasu poza ekranem czekają na `draw_next`
    pub late: bool,
    ready: Option<Ready>,
    change: Option<Change>,
    /// szyna sprzed zmiany rozmiaru albo napisów; stoi na ekranie, dopóki ta czeka
    pub was: Option<Box<Rail>>,
}

/// Zmiany warstw po zniknięciu szyny.
pub fn flush() {
    crate::layers::windows::existing().map(|c| c.commit());
}

/// Warstwy wierszy schodzą po wierszu na obieg pętli: wszystkie naraz zajmowały całą klatkę.
fn close(mut rows: Vec<Shown>) {
    match rows.pop() {
        Some(_) => crate::lyricsview::between_frames(move || close(rows)),
        None => flush(),
    }
}

fn frame(comp: &Compositor, view: &Node, [x, y, w, h]: [f32; 4], scale: f32) -> Result<()> {
    view.place(x, y)?;
    // poświata pierwszej i ostatniej litery wychodzi poza kolumnę tekstu
    let side = 32.0 * scale;
    comp.clip(view, -side, 0.0, w + 2.0 * side, h)
}

impl Drop for Rail {
    /// Z ekranu szyna schodzi cała przy następnym commit, razem ze swoim `view`.
    fn drop(&mut self) {
        let rows = self.rows();
        slint::Timer::single_shot(CLOSE_AFTER, move || close(rows));
    }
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
        let [_, _, w, h] = rect;
        let view = comp.front()?;
        frame(&comp, &view, rect, scale)?;
        let track = comp.group(Some(&view))?;
        let sheet = Sheet::new(w, h, scale, style, false)
            .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
        Ok(Rail { comp, owner, view, track, sheet, waits: false, late: false, ready: None, change: None, was: None })
    }

    /// Gotowe wiersze w innym miejscu okna: rozciągane woła to przy każdym kroku, a `new` dopiero na końcu.
    pub fn shift(&mut self, rect: [f32; 4]) -> Result<()> {
        for r in [Some(&*self), self.was.as_deref()].into_iter().flatten() {
            frame(&r.comp, &r.view, rect, r.sheet.scale)?;
        }
        self.comp.commit()
    }

    /// W innych barwach stary tekst byłby przez chwilę nieczytelny na nowym tle, więc wtedy nie może zostać na ekranie.
    pub fn same_ink(&self, style: &Style) -> bool {
        (self.sheet.style.text, self.sheet.style.ink) == (style.text, style.ink)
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

    /// Jak `set_lines`, ale wiersze rysuje `draw_next`, po jednym: wszystkie naraz zatrzymywały okno na 40 ms.
    pub fn lay(&mut self, lines: Vec<Verse>, timing: Vec<Timing>, idx: Option<usize>) -> Result<()> {
        self.sheet.lay(lines, timing, idx);
        self.waits = true;
        self.view.set_opacity(0.0)
    }

    /// Następny krok szyny: wiersz, po ostatnim łagodne wejście, a potem okna na zapas; false, gdy nie ma co robić.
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
        if let Some(i) = near.into_iter().find(|&i| old(&self.sheet, i)) {
            // litery i warstwy wiersza razem zajmują większość klatki, a śpiewany ma jeszcze kilka okien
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
            // wypełnienie liczy się od tej chwili, a jego animacja rusza dopiero z commit
            self.comp.commit()?;
            return Ok(true);
        }
        if !waits {
            return self.comp.stock(self.owner, SPARE);
        }
        self.waits = false;
        // zmiana wiersza w trakcie rysowania przestawiła te już gotowe
        self.sync(-self.sheet.scroll.to(), 0.0)?;
        match self.was.take() {
            Some(_) => self.view.set_opacity(1.0)?,
            None => {
                let step = Step { at: 0.0, secs: 0.3, from: 0.0, to: 1.0, ease: Ease::Linear };
                self.view.fade(&self.comp.motion(&[step])?)?;
            }
        }
        self.comp.commit()?;
        // okna na zapas powstają po wejściu odtwarzacza, bo zabierały jego klatkom odświeżenia
        slint::Timer::single_shot(CLOSE_AFTER, crate::lyricsview::draw_rest);
        Ok(false)
    }

    /// Tekst poprzedniego utworu gaśnie, a warstwy znikają, gdy już go nie widać.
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
            // okna tych wierszy przejmie tekst nowego utworu, jeśli zdążą zejść przed nim
            close(rows);
        });
        Ok(())
    }

    /// Wiersze schodzą z szyny, żeby zamknąć się osobno.
    fn rows(&mut self) -> Vec<Shown> {
        self.sheet.rows.iter_mut().filter_map(|r| r.shown.take()).collect()
    }

    /// Wiersz pod myszą (`y` w px fizycznych od górnej krawędzi szyny, None poza nią).
    pub fn hover(&mut self, y: Option<f32>) -> Result<()> {
        // po ostatnim kawałku zmiany wiersza okno woła to jeszcze raz
        if self.change.is_some() {
            return Ok(());
        }
        let row = y.and_then(|y| self.sheet.row_at(y));
        if row == self.sheet.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.sheet.hover, row);
        // pod myszą cały tekst jest ostry
        if self.sheet.style.haze && old.is_some() != row.is_some() {
            self.sync(-self.sheet.scroll.now(), 0.0)?;
        }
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

    /// Kółko przesuwa listę o `dy` px fizycznych (dodatnie w dół) w granicach: auto;
    /// po chwili spokoju następna zmiana wiersza wraca do środka.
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

    /// Kliknięty wiersz staje na środku od razu, nawet zaraz po przewinięciu kółkiem.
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
        // wiersze szyny z `lay` rysuje `draw_next`
        if self.waits {
            self.track.place(0.0, -to)?;
            return self.comp.commit();
        }
        self.tidy();
        let from = to - shift;
        let mut near = self.in_view(self.sheet.reach(from), from);
        // ruch wypełnienia liczy się od końca zmiany, więc śpiewany wiersz powstaje ostatni
        near.sort_by_key(|&i| self.sheet.rows[i].state == State::Active);
        self.ready = None;
        self.change = Some(Change { from, shift, near, fresh: Vec::new() });
        self.late = true;
        Ok(())
    }

    /// Zaczęta zmiana wiersza od razu do końca.
    pub fn finish(&mut self) -> Result<()> {
        let Some(mut c) = self.change.take() else { return Ok(()) };
        self.prepare(&mut c, Duration::MAX)?;
        self.apply(c)
    }

    /// Rysuje warstwy zmiany przez najwyżej `most` i jeden kawałek; false, gdy ma już wszystkie.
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

    /// Kolejny kawałek wiersza `i`; None, gdy nie jest ostatni.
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

    /// Ruch rusza od razu, bez czekania do 12 ms na wiersze, których jeszcze nie widać.
    fn in_view(&mut self, mut near: Vec<usize>, from: f32) -> Vec<usize> {
        let all = near.len();
        near.retain(|&i| self.sheet.rows[i].shown.is_some() || self.sheet.seen(i, from));
        self.late |= near.len() < all;
        near
    }

    /// Zgaszone kroje i poświaty oddają pamięć DWM od razu: następny wiersz bywa dopiero za minutę.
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

    /// Węzły tylko dla wierszy w zasięgu przewijania od `from` (± ćwierć ekranu), reszta zwalnia warstwy.
    /// `shift` to przeskok listy, który wiersze nadrabiają falą.
    fn sync(&mut self, from: f32, shift: f32) -> Result<()> {
        // wiersze szyny z `lay` rysuje `draw_next`
        if self.waits {
            return Ok(());
        }
        let near = self.sheet.near(from);
        let near = self.in_view(near, from);
        self.tidy();
        // najpierw rysowanie, potem ruch: rysunek trwa milisekundy i rozjechałby wiersze ruszające razem
        let fresh = near.iter().map(|&i| self.draw_new(i, None)).collect::<Result<Vec<_>>>()?;
        self.show_all(&near, fresh, shift)
    }

    /// Zegar piosenki z przesunięciem tekstu; wypełnienie rusza od nowa po rozjeździe, pauzie albo zmianie tempa.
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

    /// Kolejny kawałek śpiewanego wiersza; false, gdy wszystko stoi. W czekającej szynie wiersz powstaje od nowa.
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
        // ruch wypełnienia liczy się od chwili, w której powstaje, więc idzie ostatni, tuż przed commit
        if let Some(mut m) = making.take() {
            if self.wipe_step(r.i, &mut m, &face.body, &face.text, &r.d)? {
                *making = Some(m);
                return Ok(true);
            }
            face.wipe = Some(self.end_wipe(r.i, m, &face.body, &face.text, &r.d)?);
        }
        Ok(false)
    }

    /// Grupa niepokazanego wiersza: niewidoczna, bo obce commit przed `show` pokazałoby ją nie na miejscu.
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

    /// Kolejny kawałek wypełnienia nad `over` (literami bazowymi) w grupie wiersza; false, gdy nic nie zostało.
    /// Każda śpiewana część ma własne źródło, bo pas jednej wychodzi o 0,6 em poza tekst i odsłaniałby litery drugiej.
    fn wipe_step(&self, i: usize, m: &mut Making, group: &Node, over: &Node, d: &Drawn) -> Result<bool> {
        let s = self.sheet.scale;
        let x0 = self.sheet.text_x(i);
        let [ir, ig, ib] = self.sheet.style.ink;
        // skórka bez poświat (pixel) ma ją przezroczystą
        let dim = if self.sheet.style.glows { 1.0 } else { 0.0 };
        let Some(band) = &mut m.now else {
            let Some((n, (r, frames))) = m.rows.next() else { return Ok(false) };
            let Some(timing) = self.sheet.rows[i].timing.as_ref() else { return Ok(false) };
            let f = &d.fills[n];
            let fill = match m.fill.take() {
                Some((of, fill)) if of == n => fill,
                _ => self.sheet.shadowed(&f.tile),
            };
            // każdy wiersz ekranu świeci z własnego wycinka: wspólna poświata byłaby ucięta równo w połowie odstępu
            let cut = [0.0, r.y0, fill.w as f32, r.y1];
            let above = r.y0.clamp(0.0, fill.h as f32);
            let letters = fill.crop(cut);
            let (glow, pad) = self.sheet.glow(&f.tile.crop(cut), &[(11.0, [ir, ig, ib, 0.28 * dim])]);
            let text = self.comp.layer(self.owner, Some(group), &letters.px, letters.w, letters.h)?;
            text.set_opacity(0.0)?;
            let glow = self.comp.layer(self.owner, Some(group), &glow.px, glow.w, glow.h)?;
            glow.set_opacity(0.0)?;
            // do końca blasku przed pierwszą literą, inaczej zaśpiewany wiersz miałby z lewej równą krawędź
            let full = r.w + pad + self.sheet.feather();
            let swells = self.sheet.swells(timing, f, &r);
            let mut jobs = VecDeque::new();
            if swells.is_empty() {
                jobs.push_back(Job::Whole);
            } else {
                // wiersz dzieli się na okna przy długich sylabach: w każdym jedzie ta sama krawędź, a rosną tylko one
                let mut from = -full;
                for sw in swells {
                    jobs.push_back(Job::Window(from, sw.x0, None));
                    from = sw.x1;
                    jobs.push_back(Job::Window(sw.x0, sw.x1, Some(sw)));
                }
                jobs.push_back(Job::Window(from, r.x + r.w + full, None));
                jobs.retain(|j| !matches!(j, Job::Window(x0, x1, _) if x1 <= x0));
                // poświata jedzie w całości pod oknami, bo przycięta do nich miałaby widoczne pionowe krawędzie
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
                    // litery bazowe tej sylaby rosną razem z wypełnieniem, więc znikają ze wspólnego kafelka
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

    /// Suwak z krawędzią wypełnienia: paski liter, poświaty albo obu.
    fn sweep_row(&self, b: &Band, slider: Node, left: f32, top: f32, glow: bool, text: bool) -> Result<WipeRow> {
        let (r, feather, n) = (b.row, self.sheet.feather(), FEATHER_SLICES as f32);
        slider.place(left + r.x, top)?;
        let mut slices = Vec::with_capacity(FEATHER_SLICES + 1);
        for k in 0..=FEATHER_SLICES {
            // pasek 0 to pełne wypełnienie do początku krawędzi, kolejne coraz słabiej do jej końca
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
            // bez `over` nowy węzeł leży pod rodzeństwem, więc litery idą przed poświatą
            if text {
                let t = self.comp.alias(&content, &b.text, None)?;
                t.place(0.0, b.above)?;
                // krycie na grupie kazałoby DWM składać każdy pasek osobno poza ekranem, w każdej klatce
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

    /// Dziury po rosnących sylabach we wspólnym kafelku i ruch całego wypełnienia.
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

    /// Krawędź wypełnienia R = x + (w + krawędź)·część; suwak jedzie z nią, treść pasków o tyle samo wstecz.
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

    /// Kafelek kroju w grupie wiersza, nad `under`, razem z wypełnieniem.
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
            // do `show` widać poprzedni krój
            body.set_opacity(0.0)?;
        }
        let at = (self.sheet.text_x(i), 11.0 * self.sheet.scale - d.top as f32);
        // w pełnym rozmiarze szeroki wiersz rozmywał się 6,5 ms; słabsze rozmycie w połowie rozmiaru traci kształt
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

    /// Co wiersz musi dostać w swoim nowym stanie; None, gdy może zostać, jak jest.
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
        // nieśpiewana część aktywnego wiersza ma inny kolor niż reszta, więc wejście i wyjście z niej to nowy kafelek
        let face =
            karaoke || hazed || sh.is_none_or(|sh| sh.face.wipe.is_some() || face_look(sh.drawn, boost) != look);
        let (soft, full) = (state == State::Next, state == State::Active);
        // aktywny dostaje świeżą poświatę z kafelka w swoim kroju, a miękka z poprzedniego razu się nadaje
        let glow = full || soft && sh.is_none_or(|sh| sh.soft.is_none());
        let kept = sh.filter(|sh| !karaoke && face_look(sh.drawn, boost) == look).and_then(|sh| sh.sharp.clone());
        (face || glow).then_some(Wants { face, glow, kept })
    }

    /// Rysuje to, czego brakuje wierszowi w jego nowym stanie, z liter `ready`, jeśli już są; bez ruchu i pokazywania.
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
            // nowy krój startuje w rozmiarze i miejscu, w których stoi stary
            let k = look.size / old_look.map_or(look.size, |l| l.size);
            let line = face.at.1;
            from_y += scaled(sh.h, from_scale, line) - scaled(h, from_scale / k, line);
            from_scale /= k;
            let mut old = std::mem::replace(&mut sh.face, face);
            comp.scale_fixed(&mut old.body, k)?;
            let x = if right { old.at.0 + old.w } else { old.at.0 };
            old.body.place(x * (1.0 - k), old.at.1 * (1.0 - k))?;
            // poświaty leżą w grupie obok kroju, a rysuje się je w rozmiarze 1: bez tego przeskakiwały w bok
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
            // stary schodzi dopiero pod gotowym nowym, bo dwa półprzezroczyste razem przygasłyby w połowie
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

    /// Wysokość całej listy i docelowe przewinięcie w px fizycznych, dla paska przewijania.
    pub fn extent(&self) -> (f32, f32) {
        // wiersze czekającej szyny nie mają jeszcze wysokości i pasek przewijania znikałby na chwilę
        if let Some(was) = &self.was {
            return was.extent();
        }
        self.sheet.extent()
    }

    /// Wiersz pod punktem `y` (px fizyczne od górnej krawędzi szyny) przy docelowym przewinięciu.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        self.sheet.row_at(y)
    }
}
