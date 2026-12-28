// Okładka leci z karty na stronę albumu i z paska do odtwarzacza (a po „Wstecz” z odtwarzacza na pasek).
// tylko Windows, bo ruch robi kompozytor; gdzie indziej okładka od razu stoi na miejscu
use crate::ui::{AppWindow, Coll, Fly, Nav, Pages, Playing};
use slint::{ComponentHandle, Image};
use std::time::{Duration, Instant};

/// Czas sprężyny w s: 90% drogi mija po 0,2 s.
const SECS: f64 = 0.5;
/// Tyle okładka czeka na miejscu na swój ostry obraz, zanim odsłoni to, co pod nią.
const HOLD: f64 = 1.4;
#[cfg(windows)]
const OUT: f64 = 0.12;

/// x, y, szerokość, wysokość w px logicznych.
pub type Spot = [f32; 4];

#[derive(Clone)]
struct Taken {
    img: Image,
    from: Spot,
    to_page: String,
    at: Instant,
}

/// Ostatni lot do odtwarzacza: skąd, dokąd i rozmiar okna, w którym te miejsca są prawdziwe.
struct Trip {
    from: Spot,
    to: Spot,
    window: slint::PhysicalSize,
}

#[derive(Default)]
struct St {
    /// obraz klikniętej karty i chwila kliknięcia, dla strony, która dopiero wczytuje swój
    card: Option<(Image, Instant)>,
    taken: Option<Taken>,
    trip: Option<Trip>,
    /// numer lotu: starszy nie sprząta po nowszym
    seq: u32,
}

thread_local! {
    static ST: std::cell::RefCell<St> = std::cell::RefCell::default();
}

/// Lecą tylko kwadraty: kadr teledysku na stronie albumu jest inny, a rozciągnięty wygląda gorzej niż brak ruchu.
fn square([_, _, w, h]: Spot) -> bool {
    w >= 8.0 && (w - h).abs() <= 0.02 * w
}

fn take(img: Image, from: Spot, to_page: String) {
    ST.with_borrow_mut(|s| {
        s.card = (to_page != "player").then(|| (img.clone(), Instant::now()));
        s.taken = Some(Taken { img, from, to_page, at: Instant::now() }).filter(|t| square(t.from) && t.img.size().width > 0);
    });
}

/// Okładka klikniętej przed chwilą karty: stoi na nowej stronie, dopóki nie dojdzie ostra.
pub fn preview() -> Option<image::RgbImage> {
    let (img, at) = ST.with_borrow_mut(|s| s.card.take())?;
    let buf = img.to_rgb8().filter(|_| at.elapsed() < Duration::from_millis(400))?;
    image::RgbImage::from_raw(buf.width(), buf.height(), buf.as_bytes().to_vec())
}

/// Zmiana strony: kliknięta przed chwilą okładka rusza, a lot w toku znika razem ze stroną, na którą leciał.
pub fn leave(w: &AppWindow, from: &str, to: &str) {
    let fly = w.global::<Fly>();
    if from == "player" && returns(w) {
        let trip = ST.with_borrow_mut(|s| (s.taken.take(), s.trip.take()).1);
        // przy pauzie okładka jest mniejsza niż w chwili lądowania
        let at = spot(w).map(|s| s.0);
        // warstwę z `hold` podmienia dopiero nowa, bez klatki przerwy
        next(w);
        if let Some(t) = trip {
            fly_to(w, w.global::<Playing>().get_art(), at.unwrap_or(t.to), t.from, 10.0, |_| true);
        }
        return;
    }
    stop(w);
    let taken = ST.with_borrow_mut(|s| s.taken.take());
    if !crate::veil::allowed(w) || from == "player" {
        return;
    }
    let fresh = |t: &Taken| to.starts_with(&t.to_page) && t.at.elapsed() < Duration::from_secs(1);
    let Some(t) = taken.filter(fresh) else { return };
    let seq = ST.with_borrow_mut(|s| {
        s.taken = Some(t);
        s.seq
    });
    fly.set_on(true);
    fly.set_wait(true);
    let weak = w.as_weak();
    // strona bez miejsca na okładkę nigdy go nie poda
    slint::Timer::single_shot(Duration::from_millis(600), move || {
        let Some(w) = weak.upgrade() else { return };
        if w.global::<Fly>().get_wait() && ST.with_borrow(|s| s.seq) == seq {
            stop(&w);
        }
    });
}

/// Okładka na stronie odtwarzacza i promień jej rogów; None, gdy na jej miejscu jest film albo niczego nie ma.
pub fn spot(w: &AppWindow) -> Option<(Spot, f32)> {
    let p = w.global::<Playing>();
    let at = [p.get_art_x(), p.get_art_y(), p.get_art_w(), p.get_art_h()];
    let still = p.get_has_art() && !p.get_video_mode() && !p.get_cover_loop();
    (still && w.global::<Nav>().get_tab() == "player" && square(at)).then(|| (at, p.get_art_r()))
}

/// Okładka odtwarzacza jako nieruchoma warstwa w `at`; okno przestaje ją rysować, póki nie ruszy przez `glide`.
#[cfg(windows)]
pub fn hold(w: &AppWindow, at: Spot, radius: f32) {
    next(w);
    w.global::<Fly>().set_on(true);
    if let Err(e) = layers::start(w, &w.global::<Playing>().get_art(), at, at, radius) {
        zenith_player_lib::diag::warn(format!("[app] cover flight: {e}"));
        stop(w);
    }
}

/// Okładka z `hold` jedzie na swoje nowe miejsce na stronie; bez niego od razu znika.
#[cfg(windows)]
pub fn glide(w: &AppWindow, from: Spot) {
    match spot(w) {
        Some((to, radius)) => fly_to(w, w.global::<Playing>().get_art(), from, to, radius, |w| w.global::<Playing>().get_has_art()),
        None => stop(w),
    }
}

/// Okładka wróci z odtwarzacza na pasek: przyleciała stamtąd, a okno ma dalej ten sam rozmiar.
pub fn returns(w: &AppWindow) -> bool {
    let size = w.window().size();
    crate::veil::allowed(w)
        && w.global::<Playing>().get_has_art()
        && ST.with_borrow(|s| s.trip.as_ref().is_some_and(|t| t.window == size))
}

fn next(w: &AppWindow) {
    ST.with_borrow_mut(|s| s.seq += 1);
    let fly = w.global::<Fly>();
    fly.set_wait(false);
    fly.set_on(false);
}

pub fn stop(w: &AppWindow) {
    next(w);
    #[cfg(windows)]
    layers::drop_all();
}

fn land(w: &AppWindow, to: Spot, radius: f32) {
    w.global::<Fly>().set_wait(false);
    let Some(t) = ST.with_borrow_mut(|s| s.taken.take()).filter(|_| square(to)) else {
        return stop(w);
    };
    if t.to_page == "player" {
        ST.with_borrow_mut(|s| s.trip = Some(Trip { from: t.from, to, window: w.window().size() }));
        fly_to(w, t.img, t.from, to, radius, |w| w.global::<Playing>().get_has_art());
    } else {
        fly_to(w, t.img, t.from, to, radius, |w| w.global::<Coll>().get_cover_loaded());
    }
}

/// Lot warstwy z `img`; po dojeździe zostaje, aż `ready` potwierdzi, że pod nią stoi ostry obraz.
fn fly_to(w: &AppWindow, img: Image, from: Spot, to: Spot, radius: f32, ready: fn(&AppWindow) -> bool) {
    #[cfg(windows)]
    if let Err(e) = layers::start(w, &img, from, to, radius) {
        zenith_player_lib::diag::warn(format!("[app] cover flight: {e}"));
        return stop(w);
    }
    #[cfg(not(windows))]
    let _ = (img, from, to, radius);
    let seq = ST.with_borrow(|s| s.seq);
    let (weak, start) = (w.as_weak(), Instant::now());
    let place = |w: &AppWindow| (w.global::<Pages>().get_y(), w.window().size());
    let was = place(w);
    let timer = std::rc::Rc::new(slint::Timer::default());
    let own = timer.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(w) = weak.upgrade().filter(|_| ST.with_borrow(|s| s.seq) == seq) else {
            return own.stop();
        };
        let t = start.elapsed().as_secs_f64();
        // przewinięta strona albo inne okno odjechałyby spod warstwy
        let moved = place(&w) != was;
        if !moved && t < HOLD && (t < SECS || !ready(&w)) {
            return;
        }
        own.stop();
        if moved {
            return stop(&w);
        }
        w.global::<Fly>().set_on(false);
        #[cfg(windows)]
        layers::fade(seq);
    });
}

pub fn install(w: &AppWindow) {
    let fly = w.global::<Fly>();
    fly.on_take(|img, x, y, wd, h, page| take(img, [x, y, wd, h], page.into()));
    let weak = w.as_weak();
    fly.on_land(move |x, y, wd, h, r| {
        if let Some(w) = weak.upgrade() {
            land(&w, [x, y, wd, h], r);
        }
    });
}

#[cfg(windows)]
mod layers {
    use super::{Spot, OUT, SECS};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{for_veil, Node};
    use crate::ui::AppWindow;
    use std::cell::RefCell;
    use std::time::Duration;
    use windows::core::Result;
    use windows::Win32::Foundation::HWND;

    struct Flight {
        owner: HWND,
        img: slint::Image,
        side: usize,
        group: Node,
        picture: Node,
    }

    thread_local! {
        static F: RefCell<Option<Flight>> = const { RefCell::new(None) };
    }

    /// Zdejmuje warstwę lotu; znika z ekranu dopiero z następnym commit.
    fn clear() -> Option<HWND> {
        let Flight { owner, group, picture, .. } = F.take()?;
        drop((picture, group));
        Some(owner)
    }

    pub fn drop_all() {
        if let Some(owner) = clear() {
            let _ = for_veil(owner).and_then(|c| c.commit());
        }
    }

    /// Środkowy kwadrat obrazu: kadr teledysku 16:9 leciał rozciągnięty na szerokość, a ląduje w kwadracie.
    pub(super) fn middle<T>(px: &[T], w: usize, h: usize) -> (impl Iterator<Item = &T>, usize) {
        let side = w.min(h);
        let (x, y) = ((w - side) / 2, (h - side) / 2);
        let rows = px.chunks_exact(w).skip(y).take(side);
        (rows.flat_map(move |r| &r[x..x + side]), side)
    }

    pub fn start(w: &AppWindow, img: &slint::Image, from: Spot, to: Spot, radius: f32) -> Result<()> {
        let Some(owner) = crate::chrome::hwnd_of(w) else { return Ok(()) };
        let k = slint::ComponentHandle::window(w).scale_factor();
        let comp = for_veil(owner)?;
        let (mut group, picture, side) = match F.take() {
            // „Kino” podaje tę samą okładkę trzy razy, a każda jej kopia trwała 3–5 ms
            Some(f) if f.owner == owner && f.img == *img => {
                comp.raise(&f.group)?;
                f.group.set_opacity(1.0)?;
                (f.group, f.picture, f.side)
            }
            old => {
                let Some(px) = img.to_rgba8_premultiplied() else {
                    F.set(old);
                    return Ok(());
                };
                let argb = |p: &slint::Rgba8Pixel| u32::from_be_bytes([p.a, p.r, p.g, p.b]);
                let (square, side) = middle(px.as_slice(), px.width() as usize, px.height() as usize);
                let pixels: Vec<u32> = square.map(argb).collect();
                drop(px);
                let group = comp.veil()?;
                let mut picture = comp.layer(owner, Some(&group), &pixels, side as i32, side as i32)?;
                // stała skala 1 włącza wygładzanie dwuliniowe, bo grupa zmienia rozmiar w każdej klatce
                comp.scale_fixed(&mut picture, 1.0)?;
                (group, picture, side)
            }
        };
        let size = side as f32;
        comp.clip_round(&picture, size, size, radius * size / to[2])?;
        let x = |s: Spot| crate::layers::flip_x(slint::ComponentHandle::window(w), s[0] * k, s[2] * k);
        let ride = |from: f32, to: f32| comp.motion(&[Step { at: 0.0, secs: SECS, from, to, ease: Ease::Spring(0.0) }]);
        group.move_x(&ride(x(from), x(to))?)?;
        group.move_y(&ride(from[1] * k, to[1] * k)?)?;
        comp.scale(&mut group, 0.0, 0.0, &ride(from[2] * k / size, to[2] * k / size)?)?;
        comp.commit()?;
        F.set(Some(Flight { owner, img: img.clone(), side, group, picture }));
        Ok(())
    }

    /// Klatka z obrazem na miejscu już jest, więc warstwa nad nią gaśnie.
    pub fn fade(seq: u32) {
        let live = move || super::ST.with_borrow(|s| s.seq) == seq;
        slint::Timer::single_shot(Duration::from_millis(40), move || {
            let out = |f: &Flight| -> Result<()> {
                let comp = for_veil(f.owner)?;
                let step = Step { at: 0.0, secs: OUT, from: 1.0, to: 0.0, ease: Ease::Linear };
                f.group.fade(&comp.motion(&[step])?)?;
                comp.commit()
            };
            if live() {
                let _ = F.with_borrow(|f| f.as_ref().map(out));
            }
            slint::Timer::single_shot(Duration::from_secs_f64(OUT + 0.02), move || {
                if live() {
                    drop_all();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fresh_square_cover_takes_off() {
        assert!(square([0.0, 0.0, 173.0, 173.0]));
        assert!(!square([0.0, 0.0, 280.0, 157.5]), "kadr teledysku");
        assert!(!square([0.0; 4]), "strona bez ułożonej okładki");
        take(Image::default(), [0.0, 0.0, 50.0, 50.0], "player".into());
        assert!(ST.with_borrow(|s| s.taken.is_none()), "karta bez obrazu");
    }

    #[test]
    fn a_small_cover_does_not_fly_but_stands_on_the_new_page_once() {
        let img = Image::from_rgb8(slint::SharedPixelBuffer::new(44, 44));
        take(img.clone(), [0.0; 4], String::new());
        assert!(ST.with_borrow(|s| s.taken.is_none()));
        assert_eq!(preview().map(|i| i.dimensions()), Some((44, 44)));
        assert!(preview().is_none(), "następna strona nie dostaje cudzej okładki");
        take(img, [0.0, 0.0, 50.0, 50.0], "player".into());
        assert!(preview().is_none(), "okładka z paska należy do odtwarzacza");
    }

    #[cfg(windows)]
    #[test]
    fn a_wide_thumbnail_flies_as_its_middle_square() {
        let px: Vec<u32> = (0..8).collect();
        let cut = |w, h| layers::middle(&px, w, h).0.copied().collect::<Vec<_>>();
        assert_eq!(cut(4, 2), [1, 2, 5, 6]);
        assert_eq!(cut(2, 4), [2, 3, 4, 5]);
    }
}
