// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
#[cfg(target_os = "windows")]
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use i_slint_core::timers::{Timer, TimerMode};

#[cfg(target_vendor = "apple")]
mod apple_display_link;

use crate::winitwindowadapter::{WindowVisibility, WinitWindowAdapter};

pub fn create_frame_throttle(
    window_adapter: Weak<WinitWindowAdapter>,
    _winit_window: &winit::window::Window,
    _is_wayland: bool,
) -> Box<dyn FrameThrottle> {
    // Winit already schedules web redraws through requestAnimationFrame.
    if cfg!(target_arch = "wasm32") || _is_wayland {
        WinitBasedFrameThrottle::create()
    } else {
        #[cfg(target_vendor = "apple")]
        if let Some(throttle) =
            apple_display_link::try_create(window_adapter.clone(), _winit_window)
        {
            return throttle;
        }
        TimerBasedFrameThrottle::create(window_adapter, _winit_window)
    }
}

pub trait FrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window);

    /// Zenith: okno właśnie złożyło klatkę.
    fn drawn(&self) {}
}

thread_local! {
    static DUE: Cell<bool> = const { Cell::new(false) };
}

/// Zenith: zegar wezwał już klatkę, a okno jej nie złożyło: długa praca zaczęta teraz zabierze jej odświeżenie.
pub fn frame_due() -> bool {
    DUE.get()
}

struct TimerBasedFrameThrottle {
    window_adapter: Weak<WinitWindowAdapter>,
    timer: Rc<Timer>,
    pace: Rc<Pace>,
}

/// Zenith: klatka rusza tak, żeby jej piksele trafiły do okna krótko po odświeżeniu, a przy wolnym ekranie w połowie
/// odstępu: im dalej do następnego odświeżenia, tym dłuższa klatka jeszcze w swoim się zmieści.
#[derive(Default)]
struct Pace {
    /// HWND okna
    #[cfg(all(feature = "renderer-software", target_os = "windows"))]
    key: Cell<isize>,
    period: Cell<Duration>,
    screen: RefCell<Option<Screen>>,
    /// odświeżenie, od którego liczy się siatka; bez zegara ekranu początek ruchu
    grid: Cell<Option<Instant>>,
    began: Cell<Option<Instant>>,
    /// zwykły czas klatki od jej początku do pikseli w oknie, bez czekania
    usual: Cell<Duration>,
    /// odświeżenie, po którym mają się pokazać piksele składanej klatki
    after: Cell<Option<Instant>>,
}

impl Pace {
    /// Za ile ruszyć z następną klatką; ta jest w oknie od `at` albo maluje ją jeszcze inny wątek, zwykle przez `paint`,
    /// a okno czekało `idle`. `crowded`: rusza się też drugie okno, więc gotowa klatka nie poczeka na swoje odświeżenie.
    /// Klatka bez zmian (`at` puste) skończona chwilę po odświeżeniu nie zabiera go następnej.
    fn next(&self, now: Instant, at: Option<Instant>, paint: Duration, idle: Duration, crowded: bool) -> Option<Duration> {
        let took = (now + paint).saturating_duration_since(self.began.take()? + idle);
        let period = self.period.get();
        let usual = typical(self.usual.get(), took);
        self.usual.set(usual);
        let (at, after) = (at.unwrap_or_else(|| now - period / 4), self.after.get());
        let vblank = self.vblank_after(shown(at, after, period, paint));
        // siatka drga o kilkadziesiąt µs, a dwie klatki na jedno odświeżenie kręciłyby się w kółko
        let vblank = if after.is_some_and(|a| vblank < a + period / 2) { vblank + period } else { vblank };
        self.after.set(Some(vblank));
        let wait = (vblank + phase(period)).saturating_duration_since(now + usual.max(LEAD));
        // pokazana za wcześnie zajęłaby odświeżenie poprzedniej, a następna przeskoczyłaby jedno
        Some(if crowded { wait.max(vblank.saturating_duration_since(now)) } else { wait })
    }

    /// Pierwsze odświeżenie po `at`.
    fn vblank_after(&self, at: Instant) -> Instant {
        if let Some(last) = self.screen.borrow().as_ref().and_then(Screen::vblank) {
            self.grid.set(Some(last));
        }
        let period = self.period.get();
        let grid = self.grid.get().unwrap_or(at);
        let rest = |d: Duration| Duration::from_nanos((d.as_nanos() % period.as_nanos().max(1)) as u64);
        // siatka z tej chwili może być już za klatką oddaną przed długą pracą
        if grid > at { at + rest(grid - at) } else { at + period - rest(at - grid) }
    }
}

/// Kiedy oddana klatka jest w oknie. Połowa malowania, a nie koniec: skończona tuż przed odświeżeniem ma liczyć się do
/// wcześniejszego. `after` dalsze niż odstęp to klatki bez zmian, które niczego nie pokazały.
fn shown(now: Instant, after: Option<Instant>, period: Duration, paint: Duration) -> Instant {
    after.map_or(now, |a| a.clamp(now, now + period)) + paint / 2
}

/// Jak długo po odświeżeniu mają być gotowe piksele: reszta odstępu, najlepiej 4 ms, to zapas na dłuższą klatkę.
fn phase(period: Duration) -> Duration {
    let early = period.saturating_sub(Duration::from_millis(4)).max(Duration::from_millis(1));
    early.min(period / 2)
}

/// Składanie rusza co najmniej tyle przed chwilą z `phase`: malowanie i tak czeka na odświeżenie, a pojedyncza klatka
/// dwa razy dłuższa od zwykłej jeszcze zdąży.
const LEAD: Duration = Duration::from_millis(4);

/// Zwykły czas klatki rośnie od razu, bo długie chodzą seriami, a maleje powoli.
fn typical(was: Duration, took: Duration) -> Duration {
    if was.is_zero() {
        took
    } else if took > was {
        (was + took) / 2
    } else {
        (was * 15 + took) / 16
    }
}

impl TimerBasedFrameThrottle {
    fn create(window_adapter: Weak<WinitWindowAdapter>, _window: &winit::window::Window) -> Box<dyn FrameThrottle> {
        let pace = Rc::new(Pace::default());
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        {
            crate::renderer::pool::hurry();
            pace.key.set(crate::renderer::bands::key(_window));
        }
        Box::new(Self { window_adapter, timer: Default::default(), pace })
    }
}

impl FrameThrottle for TimerBasedFrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
        if self.timer.running() {
            return;
        }
        winit_window.request_redraw();
        DUE.set(true);
        let monitor = winit_window.current_monitor();
        let refresh_interval_millihertz = monitor
            .as_ref()
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .filter(|&millihertz| millihertz != 0)
            .unwrap_or(60000) as u64;
        let window_adapter = self.window_adapter.clone();
        let timer = Rc::downgrade(&self.timer);
        // Zenith: 1000 / 144 to 6,944 ms, a nie 6
        let interval = Duration::from_nanos(1_000_000_000_000 / refresh_interval_millihertz);
        self.pace.period.set(interval);
        self.pace.screen.replace(monitor.and_then(|m| Screen::open(&m, interval)));
        self.pace.grid.set(Some(Instant::now()));
        self.pace.began.set(Some(Instant::now()));
        self.pace.after.set(None);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        {
            crate::renderer::bands::not_before(self.pace.key.get(), None);
            crate::renderer::bands::idled();
        }
        let pace = self.pace.clone();
        self.timer.start(TimerMode::Repeated, interval, move || {
            let Some(adapter) = window_adapter.upgrade() else { return };
            #[cfg(all(feature = "renderer-software", target_os = "windows"))]
            crate::renderer::bands::tidy();
            if adapter.pending_redraw()
                && adapter.visibility() != WindowVisibility::Hidden
                && !adapter.is_minimized_on_screen()
                && let Some(winit_window) = adapter.winit_window()
            {
                winit_window.request_redraw();
                DUE.set(true);
                pace.began.set(Some(Instant::now()));
                // właściwą chwilę następnej klatki ustawi `drawn`; ta jest na wypadek, gdyby okno się nie narysowało
                if let Some(timer) = timer.upgrade() {
                    let now = Instant::now();
                    timer.set_interval(pace.vblank_after(now) - now);
                }
            } else {
                // Showing a hidden window draws it.
                // Windows sends no WM_PAINT to a minimized window, and repaints it on restore.
                adapter.cancel_pending_redraw();
                // ostatnia klatka ruchu trzyma piksele przewijanej treści
                #[cfg(all(feature = "renderer-software", target_os = "windows"))]
                {
                    crate::renderer::bands::finish_own(pace.key.get());
                    crate::renderer::bands::not_before(pace.key.get(), None);
                }
                pace.screen.take();
                if let Some(timer) = timer.upgrade() {
                    timer.stop();
                }
            }
        });
    }

    fn drawn(&self) {
        DUE.set(false);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        let (left, idle) = (crate::renderer::bands::to_paint(self.pace.key.get()), crate::renderer::bands::idled());
        #[cfg(not(all(feature = "renderer-software", target_os = "windows")))]
        let (left, idle) = (Duration::ZERO, Duration::ZERO);
        let now = Instant::now();
        // zegar animacji budzi też stojące okno, a jego puste klatki nie mają zabierać czekania drugiemu
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        let painted = crate::renderer::bands::painted(self.pace.key.get());
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        let at = crate::renderer::bands::shown().or(painted.then_some(now));
        #[cfg(not(all(feature = "renderer-software", target_os = "windows")))]
        let at = Some(now);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        let crowded = left.is_zero() && !crate::renderer::bands::alone(self.pace.key.get());
        #[cfg(not(all(feature = "renderer-software", target_os = "windows")))]
        let crowded = false;
        let wait = self.pace.next(now, at, left, idle, crowded);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        crate::renderer::bands::not_before(
            self.pace.key.get(),
            self.pace.after.get().filter(|_| wait.is_some() && self.timer.running()).map(|a| (a, painted)),
        );
        if self.timer.running() {
            wait.into_iter().for_each(|w| self.timer.set_interval(w));
        } else {
            // klatka spoza zegara: nikt później nie zwolni jej pamięci
            #[cfg(all(feature = "renderer-software", target_os = "windows"))]
            crate::renderer::bands::finish_own(self.pace.key.get());
        }
    }
}

/// D3DKMT_GETSCANLINE
#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Default)]
struct Scan {
    adapter: u32,
    source: u32,
    blank: u8,
    line: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "gdi32")]
unsafe extern "system" {
    fn D3DKMTGetScanLine(scan: *mut Scan) -> i32;
    fn D3DKMTCloseAdapter(adapter: *const u32) -> i32;
}

/// Zenith: zegar ekranu z numeru wysyłanej linii. DWM podaje tylko główny ekran, a po bezruchu
/// przez ok. 100 ms myli się o milisekundę i podaje odstęp dłuższy nawet o 17%.
#[cfg(target_os = "windows")]
pub struct Screen {
    period: Duration,
    last: Arc<Mutex<Option<Instant>>>,
}

#[cfg(target_os = "windows")]
type Order = (Duration, std::sync::Weak<Mutex<Option<Instant>>>);

#[cfg(target_os = "windows")]
type Seen = (winit::monitor::MonitorHandle, winit::dpi::PhysicalSize<u32>);

/// Wątki zegara czekające na następną klatkę: sekunda w pasku budzi okno na jedną, a nowy wątek ze sterownikiem
/// kosztował pół jej rysowania.
#[cfg(target_os = "windows")]
static SPARE: Mutex<Vec<(std::thread::ThreadId, Seen, mpsc::Sender<Order>)>> = Mutex::new(Vec::new());

#[cfg(target_os = "windows")]
impl Screen {
    /// Pyta osobny wątek, bo sterownik zajęty przez inny program trzyma pytanie o linię nawet 100 ms.
    pub fn open(monitor: &winit::monitor::MonitorHandle, period: Duration) -> Option<Self> {
        let screen = Self { period, last: Default::default() };
        let order = (period, Arc::downgrade(&screen.last));
        let seen = (monitor.clone(), monitor.size());
        {
            let mut spare = SPARE.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(i) = spare.iter().position(|(_, s, _)| *s == seen) {
                // pod blokadą, żeby wątek, który właśnie rezygnuje z czekania, znalazł to zamówienie
                spare.swap_remove(i).2.send(order).ok()?;
                return Some(screen);
            }
        }
        let clock = std::thread::Builder::new().name("zenith-clock".into());
        clock.spawn(move || Self::run(seen, order)).ok()?;
        Some(screen)
    }

    fn run(seen: Seen, mut order: Order) {
        let Some(line) = Line::open(&seen.0) else { return };
        let (me, (tx, orders)) = (std::thread::current().id(), mpsc::channel());
        loop {
            let mut known = false;
            while let Some(last) = order.1.upgrade() {
                let vblank = line.vblank(order.0);
                known = vblank.is_some();
                if known {
                    *last.lock().unwrap_or_else(|p| p.into_inner()) = vblank;
                }
                drop(last);
                // w 50 ms siatka odjeżdża najwyżej o kilkadziesiąt mikrosekund
                std::thread::sleep(Duration::from_millis(if known { 50 } else { 2 }));
            }
            if !known {
                // po restarcie sterownika linię poda dopiero otwarty od nowa
                return;
            }
            SPARE.lock().unwrap_or_else(|p| p.into_inner()).push((me, seen.clone(), tx.clone()));
            order = match orders.recv_timeout(Duration::from_secs(10)) {
                Ok(next) => next,
                Err(_) => {
                    let mut spare = SPARE.lock().unwrap_or_else(|p| p.into_inner());
                    spare.retain(|(id, ..)| *id != me);
                    match orders.try_recv() {
                        Ok(next) => next,
                        Err(_) => return,
                    }
                }
            };
        }
    }

    /// Ostatnie odświeżenie; None, dopóki wątek go nie zna.
    pub fn vblank(&self) -> Option<Instant> {
        let last = (*self.last.lock().unwrap_or_else(|p| p.into_inner()))?;
        let now = Instant::now();
        let ago = now.saturating_duration_since(last).as_nanos() % self.period.as_nanos().max(1);
        now.checked_sub(Duration::from_nanos(ago as u64))
    }
}

#[cfg(target_os = "windows")]
struct Line {
    adapter: u32,
    source: u32,
    lines: u32,
}

#[cfg(target_os = "windows")]
impl Line {
    /// None, gdy system nie podaje linii tego ekranu, np. przez pulpit zdalny.
    fn open(monitor: &winit::monitor::MonitorHandle) -> Option<Self> {
        /// D3DKMT_OPENADAPTERFROMHDC
        #[repr(C)]
        #[derive(Default)]
        struct Open {
            dc: isize,
            adapter: u32,
            luid: [u32; 2],
            source: u32,
        }
        #[link(name = "gdi32")]
        unsafe extern "system" {
            fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const u8) -> isize;
            fn DeleteDC(dc: isize) -> i32;
            fn D3DKMTOpenAdapterFromHdc(open: *mut Open) -> i32;
        }
        let name: Vec<u16> = monitor.name()?.encode_utf16().chain([0]).collect();
        let null = std::ptr::null();
        let mut open = Open::default();
        // SAFETY: nazwa kończy się zerem, struktura żyje do końca funkcji, a DC jest zwalniane zaraz po użyciu
        let found = unsafe {
            open.dc = CreateDCW(name.as_ptr(), null, null, std::ptr::null());
            let found = open.dc != 0 && D3DKMTOpenAdapterFromHdc(&mut open) == 0;
            DeleteDC(open.dc);
            found
        };
        // wygaszanie to ok. 4% linii
        let lines = monitor.size().height * 26 / 25;
        let screen = found.then_some(Self { adapter: open.adapter, source: open.source, lines })?;
        (lines > 0).then_some(screen)
    }

    /// Chwila, w której DWM czyta okna: 0,25 ms po linii 0 (mediana z DCompositionGetStatistics 0,23–0,33).
    /// None, gdy ekran zniknął, sterownik wstał od nowa albo zwlekał i nie wiadomo, kiedy odczytał linię.
    fn vblank(&self, period: Duration) -> Option<Instant> {
        let asked = Instant::now();
        let mut scan = Scan { adapter: self.adapter, source: self.source, ..Default::default() };
        // SAFETY: wskaźnik na zmienną lokalną, adapter otwarty do Drop
        if unsafe { D3DKMTGetScanLine(&mut scan) } != 0 {
            return None;
        }
        let now = Instant::now();
        let fresh = now - asked < Duration::from_micros(200);
        let line = now.checked_sub(period * scan.line.min(self.lines) / self.lines).filter(|_| fresh)?;
        // odstęp wcześniej, bo `ago` w `Screen::vblank` liczy się tylko od przeszłości
        (line + Duration::from_micros(250)).checked_sub(period)
    }
}

#[cfg(target_os = "windows")]
impl Drop for Line {
    fn drop(&mut self) {
        // SAFETY: uchwyt z `open`, zwalniany raz
        unsafe { D3DKMTCloseAdapter(&self.adapter) };
    }
}

#[cfg(not(target_os = "windows"))]
pub enum Screen {}

#[cfg(not(target_os = "windows"))]
impl Screen {
    pub fn open(_: &winit::monitor::MonitorHandle, _: Duration) -> Option<Self> {
        None
    }

    pub fn vblank(&self) -> Option<Instant> {
        match *self {}
    }
}

struct WinitBasedFrameThrottle;

impl WinitBasedFrameThrottle {
    fn create() -> Box<dyn FrameThrottle> {
        Box::new(Self)
    }
}

impl FrameThrottle for WinitBasedFrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
        winit_window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zgubione odświeżenia ekranu 200 Hz; klatka to (składanie, malowanie obok) w µs.
    fn lost(frames: &[(u64, u64)]) -> u64 {
        let period = Duration::from_millis(5);
        let zero = Instant::now();
        let slot = |t: Instant| ((t - zero).as_nanos() / period.as_nanos()) as u32;
        let (mut start, mut painted, mut usual, mut guess) = (zero, zero, Duration::ZERO, Duration::ZERO);
        let (mut lost, mut last, mut after) = (0, None, None);
        for &(build, paint) in frames {
            let built = start + Duration::from_micros(build);
            let ready = built.max(painted);
            painted = after.map_or(ready, |a| ready.max(a)) + Duration::from_micros(paint);
            lost += last.map_or(0, |l| slot(painted).saturating_sub(l + 1) as u64);
            last = Some(slot(painted));
            usual = typical(usual, built + guess - start);
            let vblank = zero + period * (slot(shown(ready, after, period, guess)) + 1);
            after = Some(vblank);
            start = ready + (vblank + phase(period)).saturating_duration_since(ready + usual.max(LEAD));
            guess = Duration::from_micros(paint);
        }
        lost
    }

    #[test]
    fn frames_near_the_usual_time_keep_every_refresh() {
        let alone = |works: &[u64]| lost(&works.iter().map(|w| (*w, 0)).collect::<Vec<_>>());
        assert_eq!(alone(&[4000, 4000, 6200, 4000, 2500, 4000, 6000, 3000, 6000, 4000, 4000]), 0);
        assert_eq!(alone(&[1000, 1000, 3000, 1000, 1000]), 0);
        assert_eq!(alone(&[4000, 4000, 12_000, 4000, 4000]), 2, "te dwa zajęła sama klatka");
        assert!(alone(&[5500; 40]) <= 4, "za wolno, ale bez dodatkowych przerw");
        assert_eq!(lost(&[(4500, 1500); 40]), 0, "malowanie obok składania następnej");
        let mut one = [(500, 300); 40];
        one[20] = (3500, 3300);
        assert_eq!(lost(&one), 0, "jedna ciężka po lekkich");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn the_last_refresh_follows_from_an_older_one() {
        let (period, old) = (Duration::from_millis(5), Instant::now() - Duration::from_millis(52));
        let ago = Screen { period, last: Arc::new(Mutex::new(Some(old))) }.vblank().unwrap() - old;
        assert!(ago >= Duration::from_millis(50) && ago.as_nanos() % period.as_nanos() == 0, "{ago:?}");
    }

    #[test]
    fn a_long_painted_frame_does_not_skip_the_refresh_after_it() {
        let mut frames = [(2500, 1500); 20];
        frames[10] = (2500, 3500);
        frames[11] = (3500, 1500);
        assert_eq!(lost(&frames), 0);
    }

    #[test]
    fn frames_that_show_nothing_do_not_delay_the_next_one() {
        let still = [[(8000, 2500); 4].as_slice(), &[(700, 0); 12], &[(2900, 2600); 3]].concat();
        assert_eq!(lost(&still), 1, "tylko te po 8 ms");
    }

    #[test]
    fn a_refresh_is_counted_from_the_grid() {
        let (zero, ms) = (Instant::now(), Duration::from_millis);
        let pace = Pace { period: Cell::new(ms(5)), grid: Cell::new(Some(zero)), ..Default::default() };
        assert_eq!(pace.vblank_after(zero + ms(12)), zero + ms(15));
        assert_eq!(pace.vblank_after(zero + ms(15)), zero + ms(20));
        assert_eq!(pace.vblank_after(zero - ms(7)), zero - ms(5));
        // praca po klatce trwała 4 ms, a sama klatka zdążyła na swoje odświeżenie
        pace.began.set(Some(zero));
        assert_eq!(pace.next(zero + ms(8), Some(zero + ms(4)), ms(0), ms(0), false), Some(ms(0)));
        assert_eq!(pace.after.get(), Some(zero + ms(5)));
    }

    #[test]
    fn an_unchanged_frame_does_not_take_the_refresh_it_just_missed() {
        let (zero, us) = (Instant::now(), Duration::from_micros);
        let pace = Pace { period: Cell::new(us(5000)), grid: Cell::new(Some(zero)), after: Cell::new(Some(zero)), ..Default::default() };
        pace.began.set(Some(zero + us(1000)));
        assert_eq!(pace.next(zero + us(5020), None, us(0), us(0), false), Some(us(0)));
        assert_eq!(pace.after.get(), Some(zero + us(5000)));
        // następna pusta czeka już na kolejne odświeżenie
        pace.began.set(Some(zero + us(5020)));
        pace.next(zero + us(5100), None, us(0), us(0), false);
        assert_eq!(pace.after.get(), Some(zero + us(10_000)));
    }

    #[test]
    #[cfg(all(feature = "renderer-software", target_os = "windows"))]
    fn a_frame_after_an_unchanged_one_still_waits_for_its_refresh() {
        use crate::renderer::bands::{alone, from, not_before};
        let at = Instant::now() + Duration::from_secs(1);
        not_before(1, Some((at, false)));
        assert_eq!(from(1), Some(at));
        assert!(alone(2), "puste klatki stojącego okna to nie ruch");
        not_before(1, Some((at, true)));
        assert!(!alone(2) && alone(1));
        not_before(1, None);
        assert_eq!(from(1), None);
    }

    /// Zgubione odświeżenia dwóch okien, których klatki (w µs) rysuje na zmianę jeden wątek.
    fn lost_by_two(frames: [&[u64]; 2]) -> [u64; 2] {
        let period = Duration::from_millis(5);
        let zero = Instant::now();
        let paces = frames.map(|_| Pace { period: Cell::new(period), grid: Cell::new(Some(zero)), ..Default::default() });
        let (mut now, mut start, mut shown, mut lost) = (zero, [zero; 2], [vec![], vec![]], [0; 2]);
        while let Some(i) = (0..2).filter(|&i| shown[i].len() < frames[i].len()).min_by_key(|&i| start[i]) {
            let begun = now.max(start[i]);
            now = begun + Duration::from_micros(frames[i][shown[i].len()]);
            let slot = ((now - zero).as_nanos() / period.as_nanos()) as u64;
            lost[i] += shown[i].last().map_or(0, |l| slot.saturating_sub(l + 1));
            shown[i].push(slot);
            paces[i].began.set(Some(begun));
            start[i] = now + paces[i].next(now, Some(now), Duration::ZERO, Duration::ZERO, true).unwrap_or_default();
        }
        lost
    }

    #[test]
    fn two_moving_windows_keep_every_refresh_after_a_long_frame() {
        let main = [[20_000].as_slice(), &[2500; 80]].concat();
        assert_eq!(lost_by_two([&main, &[1000; 80]]), [0, 0]);
    }

    #[test]
    fn a_slow_screen_gets_its_pixels_in_the_middle_of_the_interval() {
        assert_eq!(phase(Duration::from_millis(5)), Duration::from_millis(1));
        assert_eq!(phase(Duration::from_millis(16)), Duration::from_millis(8));
    }
}
