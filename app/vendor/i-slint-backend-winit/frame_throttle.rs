// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use std::cell::Cell;
use std::rc::{Rc, Weak};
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
        TimerBasedFrameThrottle::create(window_adapter)
    }
}

pub trait FrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window);

    /// Zenith: okno właśnie złożyło klatkę.
    fn drawn(&self) {}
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
    period: Cell<Duration>,
    /// odświeżenie, od którego liczy się siatka, gdy ekran okna chodzi inaczej niż ten, którego pilnuje DWM
    grid: Cell<Option<Instant>>,
    began: Cell<Option<Instant>>,
    /// zwykły czas klatki od jej początku do pikseli w oknie, bez czekania
    usual: Cell<Duration>,
    /// odświeżenie, po którym mają się pokazać piksele składanej klatki
    after: Cell<Option<Instant>>,
}

impl Pace {
    /// Za ile ruszyć z następną klatką; tę maluje jeszcze inny wątek, zwykle przez `paint`, a okno czekało `idle`.
    fn next(&self, now: Instant, paint: Duration, idle: Duration) -> Option<Duration> {
        let took = (now + paint).saturating_duration_since(self.began.take()? + idle);
        let period = self.period.get();
        let usual = typical(self.usual.get(), took);
        self.usual.set(usual);
        let shown = shown(now, self.after.get(), period, paint);
        let own = || {
            let since = shown.saturating_duration_since(self.grid.get().unwrap_or(now));
            period - Duration::from_nanos((since.as_nanos() % period.as_nanos().max(1)) as u64)
        };
        let until = until_vblank(period, shown.saturating_duration_since(Instant::now()));
        let vblank = shown + until.unwrap_or_else(own);
        self.after.set(Some(vblank));
        Some((vblank + phase(period)).saturating_duration_since(now + usual))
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
    fn create(window_adapter: Weak<WinitWindowAdapter>) -> Box<dyn FrameThrottle> {
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        crate::renderer::pool::hurry();
        Box::new(Self { window_adapter, timer: Default::default(), pace: Default::default() })
    }
}

impl FrameThrottle for TimerBasedFrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
        if self.timer.running() {
            return;
        }
        winit_window.request_redraw();
        let refresh_interval_millihertz = winit_window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .filter(|&millihertz| millihertz != 0)
            .unwrap_or(60000) as u64;
        let window_adapter = self.window_adapter.clone();
        let timer = Rc::downgrade(&self.timer);
        // Zenith: 1000 / 144 to 6,944 ms, a nie 6
        let interval = Duration::from_nanos(1_000_000_000_000 / refresh_interval_millihertz);
        let start = until_vblank(interval, Duration::ZERO)
            .map(|_| Instant::now())
            .or_else(|| last_vblank(&winit_window.current_monitor()?, interval))
            .unwrap_or_else(Instant::now);
        self.pace.period.set(interval);
        self.pace.grid.set(Some(start));
        self.pace.began.set(Some(Instant::now()));
        self.pace.after.set(None);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        {
            crate::renderer::bands::not_before(None);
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
                pace.began.set(Some(Instant::now()));
                // właściwą chwilę następnej klatki ustawi `drawn`; ta jest na wypadek, gdyby okno się nie narysowało
                if let Some(timer) = timer.upgrade() {
                    let own = || {
                        let late = (start.elapsed().as_nanos() % interval.as_nanos()) as u64;
                        interval - Duration::from_nanos(late)
                    };
                    timer.set_interval(until_vblank(interval, Duration::ZERO).unwrap_or_else(own));
                }
            } else {
                // Showing a hidden window draws it.
                // Windows sends no WM_PAINT to a minimized window, and repaints it on restore.
                adapter.cancel_pending_redraw();
                // ostatnia klatka ruchu trzyma piksele przewijanej treści
                #[cfg(all(feature = "renderer-software", target_os = "windows"))]
                crate::renderer::bands::finish_frame();
                if let Some(timer) = timer.upgrade() {
                    timer.stop();
                }
            }
        });
    }

    fn drawn(&self) {
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        let (left, idle) = (crate::renderer::bands::to_paint(), crate::renderer::bands::idled());
        #[cfg(not(all(feature = "renderer-software", target_os = "windows")))]
        let (left, idle) = (Duration::ZERO, Duration::ZERO);
        let wait = self.pace.next(Instant::now(), left, idle);
        #[cfg(all(feature = "renderer-software", target_os = "windows"))]
        crate::renderer::bands::not_before(self.pace.after.get().filter(|_| wait.is_some() && self.timer.running()));
        if self.timer.running() {
            wait.into_iter().for_each(|w| self.timer.set_interval(w));
        } else {
            // klatka spoza zegara: nikt później nie zwolni jej pamięci
            #[cfg(all(feature = "renderer-software", target_os = "windows"))]
            crate::renderer::bands::finish_frame();
        }
    }
}

/// Zenith: od chwili za `ahead` do następnego odświeżenia; None na ekranie innym niż ten, którego pilnuje DWM.
#[cfg(target_os = "windows")]
fn until_vblank(interval: Duration, ahead: Duration) -> Option<Duration> {
    use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(ticks: *mut i64) -> i32;
        fn QueryPerformanceFrequency(ticks: *mut i64) -> i32;
    }
    let mut info =
        DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut now, mut freq) = (0, 0);
    // SAFETY: wskaźniki na zmienne lokalne
    unsafe {
        DwmGetCompositionTimingInfo(Default::default(), &mut info).ok()?;
        QueryPerformanceCounter(&mut now);
        QueryPerformanceFrequency(&mut freq);
    }
    let (period, vblank) = (info.qpcRefreshPeriod as i64, info.qpcVBlank as i64);
    let nanos = |ticks: i64| (ticks as i128 * 1_000_000_000 / freq.max(1) as i128) as u64;
    if period <= 0 || nanos(period).abs_diff(interval.as_nanos() as u64) > nanos(period) / 50 {
        return None;
    }
    let then = now + (ahead.as_nanos() as i128 * freq as i128 / 1_000_000_000) as i64;
    Some(Duration::from_nanos(nanos(period - (then - vblank).rem_euclid(period))))
}

/// Zenith: ostatnie odświeżenie innego ekranu niż główny, z numeru wysyłanej linii: DWM podaje zegar tylko głównego.
#[cfg(target_os = "windows")]
pub fn last_vblank(monitor: &winit::monitor::MonitorHandle, interval: Duration) -> Option<Instant> {
    /// D3DKMT_OPENADAPTERFROMHDC
    #[repr(C)]
    #[derive(Default)]
    struct Open {
        dc: isize,
        adapter: u32,
        luid: [u32; 2],
        source: u32,
    }
    /// D3DKMT_GETSCANLINE
    #[repr(C)]
    #[derive(Default)]
    struct Scan {
        adapter: u32,
        source: u32,
        blank: u8,
        line: u32,
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const u8) -> isize;
        fn DeleteDC(dc: isize) -> i32;
        fn D3DKMTOpenAdapterFromHdc(open: *mut Open) -> i32;
        fn D3DKMTGetScanLine(scan: *mut Scan) -> i32;
        fn D3DKMTCloseAdapter(adapter: *const u32) -> i32;
    }
    let name: Vec<u16> = monitor.name()?.encode_utf16().chain([0]).collect();
    let null = std::ptr::null();
    let mut open = Open::default();
    let mut scan = Scan::default();
    // SAFETY: nazwa kończy się zerem, struktury żyją do końca funkcji, a DC i adapter są zwalniane zaraz po użyciu
    let ok = unsafe {
        open.dc = CreateDCW(name.as_ptr(), null, null, std::ptr::null());
        let found = open.dc != 0 && D3DKMTOpenAdapterFromHdc(&mut open) == 0;
        DeleteDC(open.dc);
        found && {
            (scan.adapter, scan.source) = (open.adapter, open.source);
            let read = D3DKMTGetScanLine(&mut scan) == 0;
            D3DKMTCloseAdapter(&open.adapter);
            read
        }
    };
    // wygaszanie to ok. 4% linii
    let lines = monitor.size().height * 26 / 25;
    if !ok || lines == 0 {
        return None;
    }
    Instant::now().checked_sub(interval * scan.line.min(lines) / lines)
}

#[cfg(not(target_os = "windows"))]
fn last_vblank(_: &winit::monitor::MonitorHandle, _: Duration) -> Option<Instant> {
    None
}

#[cfg(not(target_os = "windows"))]
fn until_vblank(_: Duration, _: Duration) -> Option<Duration> {
    None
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
            start = ready + (vblank + phase(period)).saturating_duration_since(ready + usual);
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
    fn a_slow_screen_gets_its_pixels_in_the_middle_of_the_interval() {
        assert_eq!(phase(Duration::from_millis(5)), Duration::from_millis(1));
        assert_eq!(phase(Duration::from_millis(16)), Duration::from_millis(8));
    }
}
