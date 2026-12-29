// Zenith: rysowanie pasami prosto do okna (Windows), bez bufora wielkości okna w procesie; opis w vendor/PATCHES.md.
use super::pool;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use i_slint_renderer_software::{LineBufferProvider, PreparedFrame};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, ExtCreateRegion, GdiFlush, GetDC,
    ReleaseDC, SelectClipRgn, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    RDH_RECTANGLES, RGNDATA, RGNDATAHEADER, RGN_ERROR, SRCCOPY,
};

/// Wiersze pasa: 1080p × 64 × 4 B = 0,5 MB, a bufor mieści po pasie na wątek i jeden, który właśnie idzie do okna.
const ROWS: usize = 64;

/// Szerokość pasa rośnie o tyle pikseli, bo przy rozciąganiu okna każdy krok zakładał do 2,5 MB od nowa.
const STEP: usize = 128;

/// Kopia prostokąta okna (px fizyczne x0, y0, x1, y1) dla warstwy kompozytora nad szyną tekstu.
struct Mirror {
    id: u32,
    hwnd: isize,
    rect: [usize; 4],
    px: Vec<u32>,
    dirty: bool,
}

/// okno i to, co ma się stać po jego klatce
type Due = std::cell::RefCell<Vec<(isize, Box<dyn FnOnce()>)>>;

thread_local! {
    static MIRRORS: std::cell::RefCell<Vec<Mirror>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Zenith: jednorazowe wywołania po najbliższej klatce okna, gdy jej piksele są już na powierzchni okna.
    static AFTER: Due = const { std::cell::RefCell::new(Vec::new()) };
    /// Zenith: jak `AFTER`, ale nie czekają na piksele
    static BUILT: Due = const { std::cell::RefCell::new(Vec::new()) };
    static ON_MIRROR: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    /// nowe lustra (okno i prostokąt) nie mają pikseli, dopóki Slint nie przemaluje ich obszaru
    static BLANK: std::cell::RefCell<Vec<(isize, [usize; 4])>> = const { std::cell::RefCell::new(Vec::new()) };
    /// zmiana przezroczystości dotyczy każdego piksela, więc następna klatka idzie w całości
    pub(crate) static REPAINT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// okno z materiałem DWM za sobą dostaje alfę pikseli (premultiplied), inaczej pełne krycie
    static TRANSLUCENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// pojedyncze okna z alfą niezależnie od okna głównego (nakładka z tekstem)
    static OWN_ALPHA: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Zenith: alfa pikseli tylko dla okna `hwnd`, np. półprzezroczystej nakładki nad pulpitem.
pub fn translucent_window(hwnd: isize, on: bool) {
    OWN_ALPHA.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|h| *h != hwnd);
        if on {
            w.push(hwnd);
        }
    });
    REPAINT.with(|f| f.set(true));
}

/// Zenith: `true` zostawia kanał alfa klatki, gdy DWM komponuje okno z przezroczystością (rozmycie za oknem).
pub fn translucent(on: bool) {
    if TRANSLUCENT.with(|t| t.replace(on)) != on {
        REPAINT.with(|f| f.set(true));
    }
}

/// Zenith: od następnej klatki kopiuje piksele prostokąta okna `hwnd`; None przestaje.
pub fn mirror(id: u32, hwnd: isize, rect: Option<[usize; 4]>) {
    MIRRORS.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|x| x.id != id);
        if let Some(r @ [x0, y0, x1, y1]) = rect.filter(|r| r[2] > r[0] && r[3] > r[1]) {
            m.push(Mirror { id, hwnd, rect: r, px: vec![0; (x1 - x0) * (y1 - y0)], dirty: false });
            BLANK.with(|b| b.borrow_mut().push((hwnd, r)));
        }
    });
}

/// Zenith: obszary okna `hwnd`, które następna klatka ma przemalować dla nowych luster.
pub(crate) fn blank(hwnd: isize) -> Vec<[usize; 4]> {
    BLANK.with(|b| b.borrow_mut().extract_if(.., |x| x.0 == hwnd).map(|x| x.1).collect())
}

/// Piksele lustra (premultiplied BGRA, szerokość, wysokość), jeśli zmieniły się od ostatniego pobrania.
pub fn mirror_take(id: u32) -> Option<(Vec<u32>, usize, usize)> {
    MIRRORS.with(|m| {
        let mut m = m.borrow_mut();
        let x = m.iter_mut().find(|x| x.id == id && x.dirty)?;
        x.dirty = false;
        Some((x.px.clone(), x.rect[2] - x.rect[0], x.rect[3] - x.rect[1]))
    })
}

/// Zenith: jak `mirror_take`, ale na buforze lustra, bez kopii; zmiany pikseli zostają w nim do następnej klatki.
pub fn mirror_with(id: u32, f: impl FnOnce(&mut [u32], usize, usize)) -> bool {
    MIRRORS.with(|m| {
        let mut m = m.borrow_mut();
        let Some(x) = m.iter_mut().find(|x| x.id == id && x.dirty) else { return false };
        x.dirty = false;
        f(&mut x.px, x.rect[2] - x.rect[0], x.rect[3] - x.rect[1]);
        true
    })
}

/// Zenith: `f` raz, zaraz po następnej klatce okna `hwnd`; samo nie prosi o klatkę.
pub fn after_frame(hwnd: isize, f: impl FnOnce() + 'static) {
    AFTER.with(|a| a.borrow_mut().push((hwnd, Box::new(f))));
}

/// Zenith: `f` raz, gdy okno `hwnd` złoży następną klatkę. Jej pikseli nie czyta, więc duża maluje się dalej obok.
pub fn after_build(hwnd: isize, f: impl FnOnce() + 'static) {
    BUILT.with(|b| b.borrow_mut().push((hwnd, Box::new(f))));
}

/// Wywołane funkcje mogą zgłosić następne, więc lista jest wolna, zanim ruszą.
fn call(list: &'static std::thread::LocalKey<Due>, key: isize) {
    let due: Vec<_> = list.with(|l| l.borrow_mut().extract_if(.., |x| x.0 == key).collect());
    due.into_iter().for_each(|(_, f)| f());
}

/// Wywoływane po klatce, która zmieniła któreś lustro; nie może samo wołać `on_mirror`.
pub fn on_mirror(f: impl Fn() + 'static) {
    ON_MIRROR.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

/// Zenith: etapy klatki dla miernika. `Painting` i `Shown` przychodzą z wątku, który ją maluje.
#[derive(Clone, Copy, PartialEq)]
pub enum Stage {
    /// okno zaczyna składać klatkę
    Begun,
    /// zaczyna się malowanie
    Painting,
    /// piksele są już w oknie
    Shown,
    /// wątek okna skończył z klatką
    Done,
}

/// Zenith: miernik klatek.
pub fn each_frame(f: fn(isize, Stage)) {
    let _ = METER.set(f);
}

static METER: OnceLock<fn(isize, Stage)> = OnceLock::new();

pub(crate) fn meter(hwnd: isize, stage: Stage) {
    if let Some(f) = METER.get() {
        f(hwnd, stage);
    }
}

#[derive(Clone, Copy)]
struct Job {
    frame: *const PreparedFrame,
    to: Target,
    from: Option<Instant>,
}

// SAFETY: klatkę i pasy trzyma wątek okna, a zanim je zwolni albo użyje, czeka w `finish`
unsafe impl Send for Job {}

/// Wątek, który maluje dużą klatkę, gdy okno składa już następną. Zadanie zostaje w `job`, dopóki trwa.
#[derive(Default)]
struct Painter {
    job: Mutex<Option<Job>>,
    wake: Condvar,
    done: Condvar,
}

/// O tyle później niż duża idzie do okna mała klatka: jest gotowa od razu, a DWM czyta okna z opóźnieniem do 0,7 ms.
const LATE: Duration = Duration::from_micros(700);

/// Od tylu pikseli klatka trwa 5-6 ms, więc na ekranie 200 Hz nie zdąży, gdy ruszy dopiero po odświeżeniu.
const WHOLE: usize = 1_200_000;

/// O tyle wcześniej liczą się jej pierwsze pasy; do okna idą dopiero w swojej chwili.
const AHEAD: Duration = Duration::from_micros(1500);

/// Ile ns maluje się zwykła klatka.
static TOOK: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// okno i jego klatka oddana do malowania; zwalnia ją wątek, który ją złożył, bo ma w sobie `Rc`
    static LAST: std::cell::RefCell<Option<(isize, Box<PreparedFrame>)>> = const { std::cell::RefCell::new(None) };
    /// okna, chwila, na którą czekają ich następne piksele, i czy ostatnia klatka coś zmieniła
    static FROM: std::cell::RefCell<Vec<(isize, Instant, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// ile okno czekało na poprzednią klatkę i na odświeżenie, odkąd ktoś ostatnio pytał
    static IDLE: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
    /// kiedy piksele klatki malowanej przez wątek okna były w oknie; praca zlecona po niej trwa nawet 4 ms dłużej
    static SHOWN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Zenith: chwila z `SHOWN` od ostatniego pytania; None, gdy klatkę maluje inny wątek.
pub(crate) fn shown() -> Option<Instant> {
    SHOWN.take()
}

/// Zenith: następna klatka okna `key` czeka do podanej chwili, bo zastąpiłaby poprzednią, zanim ekran ją pokaże.
/// Po pustej (`false`) też: bez czekania klatki schodziły coraz bliżej odświeżenia i w końcu jedno omijały.
pub(crate) fn not_before(key: isize, at: Option<(Instant, bool)>) {
    FROM.with(|f| {
        let mut f = f.borrow_mut();
        f.retain(|x| x.0 != key && moving(x.1));
        f.extend(at.map(|(at, painted)| (key, at, painted)));
    });
}

pub(crate) fn from(key: isize) -> Option<Instant> {
    FROM.with(|f| f.borrow().iter().find(|x| x.0 == key).map(|x| x.1))
}

/// Żadne inne okno się nie rusza: zatrzymane na odświeżenie zatrzymywałoby też jego klatki.
pub(crate) fn alone(key: isize) -> bool {
    FROM.with(|f| f.borrow().iter().all(|x| x.0 == key || !x.2 || !moving(x.1)))
}

/// Ostatnia klatka okna `key` coś zmieniła; pytać przed `shown`.
pub(crate) fn painted(key: isize) -> bool {
    SHOWN.get().is_some() || painting(key)
}

/// Okno zamknięte w trakcie ruchu zostawia swoją chwilę w przeszłości.
fn moving(at: Instant) -> bool {
    at.elapsed() < Duration::from_millis(50)
}

pub(crate) fn key(window: &winit::window::Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Zenith: czekanie okna od ostatniego pytania; nie jest pracą nad klatką, więc nie ma przyspieszać następnej.
pub(crate) fn idled() -> Duration {
    IDLE.take()
}

fn hold(from: Option<Instant>) {
    if let Some(left) = from.and_then(|f| f.checked_duration_since(Instant::now())) {
        std::thread::sleep(left);
    }
}

fn painter() -> &'static Painter {
    static PAINTER: OnceLock<&'static Painter> = OnceLock::new();
    PAINTER.get_or_init(|| {
        let painter: &'static Painter = Box::leak(Box::default());
        let named = std::thread::Builder::new().name("zenith-paint".into()).stack_size(256 << 10);
        named.spawn(move || painter.work()).expect("paint thread");
        painter
    })
}

impl Painter {
    fn work(&self) {
        pool::hurry();
        loop {
            let mut job = self.job.lock().unwrap_or_else(|p| p.into_inner());
            while job.is_none() {
                job = self.wake.wait(job).unwrap_or_else(|p| p.into_inner());
            }
            let Some(Job { frame, to, from }) = *job else { continue };
            drop(job);
            // SAFETY: zob. `Job`
            let frame = unsafe { &*frame };
            // tylko raz na klatkę: pytanie zeruje licznik zmienionych pikseli
            let area = frame.area();
            hold(from.map(|f| if area < WHOLE { f } else { f - AHEAD }));
            let mut began = Instant::now();
            let start = || {
                hold(from);
                meter(to.hwnd, Stage::Painting);
                began = Instant::now();
            };
            // po panice brakuje pasa, ale okno nie może czekać bez końca
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| to.paint(frame, area, start)));
            meter(to.hwnd, Stage::Shown);
            let took = began.elapsed().as_nanos() as u64;
            // jedna długa klatka, np. pierwsza po bezruchu, nic nie mówi o następnych
            let was = TOOK.load(Ordering::Relaxed);
            TOOK.store(if was == 0 { took } else { (was * 7 + took) / 8 }, Ordering::Relaxed);
            *self.job.lock().unwrap_or_else(|p| p.into_inner()) = None;
            self.done.notify_all();
        }
    }
}

/// Zenith: czeka, aż oddana do malowania klatka będzie w oknie; potrzebne przed każdym czytaniem jego pikseli.
pub fn finish_frame() {
    if LAST.with(|l| l.borrow().is_none()) {
        return;
    }
    let began = Instant::now();
    let p = painter();
    let mut job = p.job.lock().unwrap_or_else(|p| p.into_inner());
    while job.is_some() {
        job = p.done.wait(job).unwrap_or_else(|p| p.into_inner());
    }
    drop(job);
    IDLE.set(IDLE.get() + began.elapsed());
    drop(LAST.take());
}

fn painting(key: isize) -> bool {
    LAST.with(|l| l.borrow().as_ref().is_some_and(|l| l.0 == key))
}

/// Jak `finish_frame`, ale klatka innego okna maluje się dalej.
pub(crate) fn finish_own(key: isize) {
    if painting(key) {
        finish_frame();
    }
}

/// Ile jeszcze potrwa malowanie oddanej klatki okna `key`, sądząc po poprzednich.
pub(crate) fn to_paint(key: isize) -> Duration {
    Duration::from_nanos(if painting(key) { TOOK.load(Ordering::Relaxed) } else { 0 })
}

/// Zwalnia pomalowaną klatkę bez czekania: trzyma piksele przewijanej treści, które po ruchu mają wrócić do systemu.
pub fn tidy() {
    if LAST.with(|l| l.borrow().is_some()) && painter().job.try_lock().is_ok_and(|j| j.is_none()) {
        drop(LAST.take());
    }
}

/// Dokąd idą pasy jednej klatki.
#[derive(Clone, Copy)]
struct Target {
    hwnd: isize,
    dc: HDC,
    mem: HDC,
    bits: *mut u32,
    width: usize,
    lanes: usize,
    solid: bool,
}

pub struct Bands {
    hwnd: HWND,
    /// trzymany między klatkami, bo samo pobranie trwało 0,15–0,25 ms, dłużej niż kopia małej klatki
    dc: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    width: usize,
    lanes: usize,
}

impl Bands {
    /// Ile pasów potrzebuje klatka: małą rysuje jeden wątek, więc na jeden pas.
    pub fn lanes(frame: &PreparedFrame, height: usize) -> usize {
        let area: usize = frame.region().iter().map(|(_, s)| s.width as usize * s.height as usize).sum();
        if area < pool::WORTH { 1 } else { height.div_ceil(ROWS).clamp(1, pool::threads() + 1) }
    }

    /// Woła wątek okna `hwnd`: tylko on może oddać DC, który tu bierze.
    pub fn new(hwnd: HWND, width: usize, lanes: usize) -> Option<Self> {
        let width = width.next_multiple_of(STEP);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -((ROWS * lanes) as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: DIB ma width·ROWS·lanes pikseli; DC i bitmapa żyją do Drop
        unsafe {
            let mem = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem);
                return None;
            };
            let old = SelectObject(mem, bmp.into());
            let dc = GetDC(Some(hwnd));
            Some(Self { hwnd, dc, mem, bmp, old, bits: bits.cast(), width, lanes })
        }
    }

    /// Bez DC okna (`GetDC` zawiódł) nie pasują nigdy, więc następna klatka pobiera go ponownie.
    pub fn fits(&self, hwnd: HWND, width: usize, lanes: usize) -> bool {
        let wide = (width..width + 2 * STEP).contains(&self.width);
        self.hwnd == hwnd && !self.dc.is_invalid() && wide && self.lanes >= lanes
    }

    /// Maluje klatkę; dużą na osobnym wątku, a okno składa już wtedy następną.
    pub fn paint(&mut self, hwnd: HWND, frame: PreparedFrame) {
        let key = hwnd.0 as isize;
        let solid = !TRANSLUCENT.with(|t| t.get()) && !OWN_ALPHA.with(|w| w.borrow().contains(&key));
        let (dc, mem, bits, width, lanes) = (self.dc, self.mem, self.bits, self.width, self.lanes);
        let to = Target { hwnd: key, dc, mem, bits, width, lanes, solid };
        let area: usize = frame.region().iter().map(|(_, s)| s.width as usize * s.height as usize).sum();
        // małą rysuje sam ten wątek, więc klatka drugiego okna jej nie przeszkadza
        if area < pool::WORTH { finish_own(key) } else { finish_frame() }
        // lustra i wywołania po klatce czytają jej piksele na wątku okna
        let read = AFTER.with(|a| a.borrow().iter().any(|x| x.0 == key)) || MIRRORS.with(|m| m.borrow().iter().any(|x| x.hwnd == key));
        if !read && area >= pool::WORTH && pool::threads() > 1 {
            let frame = LAST.with(|l| &*l.borrow_mut().insert((key, Box::new(frame))).1 as *const PreparedFrame);
            let p = painter();
            *p.job.lock().unwrap_or_else(|p| p.into_inner()) = Some(Job { frame, to, from: from(key) });
            p.wake.notify_one();
            meter(key, Stage::Done);
            call(&BUILT, key);
            return;
        }
        let began = Instant::now();
        hold(from(key).filter(|_| alone(key)).map(|f| f + LATE));
        IDLE.set(IDLE.get() + began.elapsed());
        meter(key, Stage::Painting);
        to.paint(&frame, frame.area(), || ());
        SHOWN.set((area > 0).then(Instant::now));
        meter(key, Stage::Shown);
        meter(key, Stage::Done);
        // to, co zgłosi `AFTER`, czeka na następną klatkę
        call(&BUILT, key);
        call(&AFTER, key);
        if MIRRORS.with(|m| m.borrow().iter().any(|x| x.dirty)) {
            ON_MIRROR.with(|h| {
                if let Some(f) = h.borrow().as_ref() {
                    f();
                }
            });
        }
    }
}

impl Target {
    /// Zmienione wiersze: pasy liczy kilka wątków, a ten kopiuje gotowe do okna i liczy, gdy żaden nie czeka.
    /// `start` rusza raz, przed pierwszym pasem w oknie.
    fn paint(&self, frame: &PreparedFrame, area: usize, start: impl FnOnce()) {
        let region = frame.region();
        let (mut top, mut bottom) = (usize::MAX, 0);
        for (pos, size) in region.iter() {
            top = top.min(pos.y.max(0) as usize);
            bottom = bottom.max(pos.y.max(0) as usize + size.height as usize);
        }
        let threads = pool::needed(area);
        let (key, solid, dc) = (self.hwnd, self.solid, self.dc);
        // jeden pas w kółko zostaje w pamięci podręcznej procesora
        let lanes = if threads == 1 { 1 } else { self.lanes };
        let parts: Vec<Mutex<Part>> = (0..lanes)
            .map(|n| {
                // SAFETY: pas `n` mieści się w DIB, a każdy wątek dostaje inny
                let bits = unsafe { self.bits.add(n * ROWS * self.width) };
                Mutex::new(Part { bits, width: self.width, y0: 0, solid, runs: Vec::new() })
            })
            .collect();
        let ready: Vec<_> = (top..bottom).step_by(ROWS).map(|_| AtomicBool::new(false)).collect();
        // następny pas do policzenia i pierwszy, na który nie ma jeszcze wolnego bufora
        let (next, room, more) = (AtomicUsize::new(0), Mutex::new(lanes), Condvar::new());
        let draw = |n: usize| {
            struct Done<'a>(&'a AtomicBool);
            impl Drop for Done<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Release);
                }
            }
            // także po panice, bo wątek okna czeka na każdy pas
            let _done = Done(&ready[n]);
            let mut part = parts[n % lanes].lock().unwrap_or_else(|p| p.into_inner());
            part.y0 = top + n * ROWS;
            part.runs.clear();
            pool::part(|| frame.draw(part.y0..(part.y0 + ROWS).min(bottom), &mut *part));
        };
        let take = |n: usize| next.compare_exchange(n, n + 1, Ordering::AcqRel, Ordering::Relaxed).is_ok();
        let show = |n: usize| {
            let part = parts[n % lanes].lock().unwrap_or_else(|p| p.into_inner());
            part.reflect(key);
            let blit = |r: Run| {
                let from = (n % lanes * ROWS + r.y0 - part.y0) as i32;
                let [x0, y0, x1, y1] = [r.x0, r.y0, r.x1, r.y1].map(|v| v as i32);
                // SAFETY: oba DC żyją, prostokąt mieści się w pasie i w oknie
                let _ = unsafe { BitBlt(dc, x0, y0, x1 - x0, y1 - y0, Some(self.mem), x0, from, SRCCOPY) };
            };
            let join = |a: Run, r: Run| {
                Run { x0: a.x0.min(r.x0), x1: a.x1.max(r.x1), y0: a.y0.min(r.y0), y1: a.y1.max(r.y1) }
            };
            match part.runs.iter().copied().reduce(join) {
                // każdy BitBlt kosztuje ok. 11 µs, a prostokąt obszaru przycięcia 2 µs
                Some(all) if part.runs.len() > 1 && part.clip(dc, all) => {
                    blit(all);
                    // SAFETY: jak wyżej
                    unsafe { SelectClipRgn(dc, None) };
                }
                _ => part.runs.iter().copied().for_each(blit),
            }
        };
        pool::run(
            threads,
            &|| {
                let mut end = lanes;
                loop {
                    let n = next.load(Ordering::Acquire);
                    if n >= ready.len() {
                        break;
                    }
                    if n < end {
                        if take(n) {
                            draw(n);
                        }
                        continue;
                    }
                    // kręcenie się tu w miejscu zajmowało ponad jedną trzecią czasu tych wątków przy przewijaniu listy
                    let full = |end: &mut usize| (*end..ready.len()).contains(&next.load(Ordering::Acquire));
                    let now = room.lock().unwrap_or_else(|p| p.into_inner());
                    end = *more.wait_while(now, full).unwrap_or_else(|p| p.into_inner());
                }
            },
            || {
                let mut start = Some(start);
                for at in 0..ready.len() {
                    while !ready[at].load(Ordering::Acquire) {
                        let n = next.load(Ordering::Acquire);
                        if n < ready.len() && n < at + lanes && take(n) {
                            draw(n);
                        } else {
                            std::hint::spin_loop();
                        }
                    }
                    if let Some(start) = start.take() {
                        start();
                    }
                    show(at);
                    *room.lock().unwrap_or_else(|p| p.into_inner()) = at + 1 + lanes;
                    // po wzięciu ostatniego pasa nikt już na nic nie czeka
                    if next.load(Ordering::Acquire) < ready.len() { more.notify_one() } else { more.notify_all() }
                }
            },
        );
        // SAFETY: bez argumentów; oddaje kopie tego wątku, zanim klatka uchodzi za pokazaną
        let _ = unsafe { GdiFlush() };
    }
}

impl Drop for Bands {
    fn drop(&mut self) {
        finish_frame();
        // SAFETY: obiekty utworzone w `new`, odłączamy bitmapę przed usunięciem
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
            ReleaseDC(Some(self.hwnd), self.dc);
        }
    }
}

/// Prostokąt w pasie: kolejne wiersze z tym samym zakresem kolumn.
#[derive(Clone, Copy)]
struct Run {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

/// Pas jednego wątku.
struct Part {
    bits: *mut u32,
    width: usize,
    y0: usize,
    /// okno bez materiału za sobą ma być nieprzezroczyste, a GDI bierze alfę z DIB dosłownie
    solid: bool,
    runs: Vec<Run>,
}

// SAFETY: każdy pas to osobny kawałek DIB, a GDI czyta go pod blokadą, dopiero gdy jest policzony
unsafe impl Send for Part {}

impl Part {
    fn row(&self, line: usize) -> *mut u32 {
        assert!(line >= self.y0 && line < self.y0 + ROWS);
        // SAFETY: wiersz leży w pasie, co sprawdza asercja
        unsafe { self.bits.add((line - self.y0) * self.width) }
    }

    /// Ogranicza `dc` do narysowanych prostokątów o obrysie `all`; `false`: systemowi zabrakło obiektów GDI.
    fn clip(&self, dc: HDC, all: Run) -> bool {
        let rect = |r: &Run| {
            let [left, top, right, bottom] = [r.x0, r.y0, r.x1, r.y1].map(|v| v as i32);
            RECT { left, top, right, bottom }
        };
        let head = RGNDATAHEADER {
            dwSize: size_of::<RGNDATAHEADER>() as u32,
            iType: RDH_RECTANGLES,
            nCount: self.runs.len() as u32,
            nRgnSize: 0,
            rcBound: rect(&all),
        };
        // nagłówek ma rozmiar dwóch prostokątów
        let mut data = vec![RECT::default(); 2];
        data.extend(self.runs.iter().map(rect));
        // SAFETY: nagłówek mieści się w dwóch pierwszych prostokątach, a za nim jest ich nCount; DC trzyma kopię obszaru
        unsafe {
            data.as_mut_ptr().cast::<RGNDATAHEADER>().write(head);
            let region = ExtCreateRegion(None, size_of_val(&data[..]) as u32, data.as_ptr().cast::<RGNDATA>());
            let clipped = !region.is_invalid() && SelectClipRgn(dc, Some(region)) != RGN_ERROR;
            let _ = DeleteObject(region.into());
            clipped
        }
    }

    /// Kopiuje narysowane wiersze do luster okna `hwnd`.
    fn reflect(&self, hwnd: isize) {
        MIRRORS.with(|m| {
            for mi in m.borrow_mut().iter_mut().filter(|x| x.hwnd == hwnd) {
                let [x0, y0, x1, y1] = mi.rect;
                for r in &self.runs {
                    let (a, b) = (r.x0.max(x0), r.x1.min(x1));
                    if a >= b {
                        continue;
                    }
                    for line in r.y0.max(y0)..r.y1.min(y1) {
                        let at = (line - y0) * (x1 - x0) + a - x0;
                        // SAFETY: a..b mieści się w wierszu pasa, a pas jest już policzony
                        let from = unsafe { std::slice::from_raw_parts(self.row(line).add(a), b - a) };
                        mi.px[at..at + b - a].copy_from_slice(from);
                        mi.dirty = true;
                    }
                }
            }
        });
    }
}

impl LineBufferProvider for Part {
    type TargetPixel = super::sw::SoftBufferPixel;

    fn process_line(
        &mut self,
        line: usize,
        range: core::ops::Range<usize>,
        render_fn: impl FnOnce(&mut [Self::TargetPixel]),
    ) {
        // SAFETY: wiersz pasa ma `width` pikseli i używa go tylko ten wątek
        let row = unsafe { std::slice::from_raw_parts_mut(self.row(line).cast::<Self::TargetPixel>(), self.width) };
        let row = &mut row[range.clone()];
        render_fn(row);
        if self.solid {
            for p in row {
                p.0 |= 0xff00_0000;
            }
        }
        // od końca, bo szukany prostokąt leży wśród ostatnich, a pas przewijanej listy ma ich dziesiątki
        match self.runs.iter_mut().rfind(|r| r.x0 == range.start && r.x1 == range.end && r.y1 == line) {
            Some(r) => r.y1 = line + 1,
            None => self.runs.push(Run { x0: range.start, x1: range.end, y0: line, y1: line + 1 }),
        }
    }
}

const _: () = assert!(size_of::<super::sw::SoftBufferPixel>() == 4);

