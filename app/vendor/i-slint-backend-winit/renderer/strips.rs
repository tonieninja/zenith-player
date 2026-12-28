//! Zenith: okno na macOS jako poziome pasy, każdy w swojej warstwie. softbuffer daje na każdą klatkę pusty bufor, więc
//! słupki przy utworze (13 × 12 px) rysowały i wysyłały do karty całe okno. Opis w vendor/PATCHES.md.

use super::sw::{Rows, SoftBufferPixel};
use core::ptr;
use i_slint_renderer_software::PreparedFrame;
use objc2::rc::Retained;
use objc2::msg_send;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_foundation::NSObject;
use objc2_io_surface::{
    kIOSurfaceBytesPerElement, kIOSurfaceBytesPerRow, kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat,
    kIOSurfaceWidth, IOSurfaceLockOptions, IOSurfaceRef,
};
use objc2_quartz_core::{CALayer, CATransaction};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Niższy pas to mniej pikseli na drobną zmianę, ale więcej warstw do złożenia.
const ROWS: usize = 32;

pub struct Strips {
    host: Retained<CALayer>,
    strips: Vec<Strip>,
    size: (usize, usize),
    scale: f64,
}

struct Strip {
    layer: Retained<CALayer>,
    rows: usize,
    /// bufory wspólne z kartą, ostatni jest na ekranie; obraz z pamięci system przeliczał na kolory ekranu na procesorze
    bufs: Vec<CFRetained<IOSurfaceRef>>,
}

impl Strip {
    /// Ustawia na końcu bufor, którego system już nie czyta.
    fn turn(&mut self, width: usize) -> Option<()> {
        let last = self.bufs.len().saturating_sub(1);
        let free = (0..last).find(|n| !self.bufs[*n].is_in_use());
        let next = match free {
            Some(n) => self.bufs.remove(n),
            None if self.bufs.len() < 3 => surface(width, self.rows)?,
            None => self.bufs.remove(0),
        };
        self.bufs.push(next);
        Some(())
    }
}

fn surface(width: usize, rows: usize) -> Option<CFRetained<IOSurfaceRef>> {
    // SAFETY: stałe systemu, a wartości mają typy, których wymagają klucze
    unsafe {
        let row = IOSurfaceRef::align_property(kIOSurfaceBytesPerRow, width * 4);
        let bgra = u32::from_be_bytes(*b"BGRA") as usize;
        let keys = [kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfaceBytesPerRow, kIOSurfacePixelFormat];
        let values = [width, rows, 4, row, bgra].map(|n| CFNumber::new_isize(n as isize));
        let all = CFDictionary::from_slices(&keys, &values.each_ref().map(|n| &**n));
        let surface = IOSurfaceRef::new(all.as_opaque())?;
        surface.set_value(kIOSurfaceColorSpace, kCGColorSpaceSRGB);
        Some(surface)
    }
}

impl Drop for Strips {
    fn drop(&mut self) {
        self.strips.iter().for_each(|s| s.layer.removeFromSuperlayer());
    }
}

/// Zmiana zawartości i położenia warstw naraz, bez domyślnego przenikania przez ćwierć sekundy.
pub fn at_once<T>(f: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let out = f();
    CATransaction::commit();
    out
}

impl Strips {
    pub fn fits(&self, size: (usize, usize), scale: f64) -> bool {
        self.size == size && self.scale == scale
    }

    pub fn new(window: &winit::window::Window, size: (usize, usize), scale: f64) -> Option<Self> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: uchwyt winit wskazuje żywy NSView, a rysowanie idzie w głównym wątku
        let view: &NSObject = unsafe { handle.ns_view.cast().as_ref() };
        // SAFETY: `-[NSView layer]` zwraca opcjonalną warstwę
        let root: Option<Retained<CALayer>> = unsafe { msg_send![view, layer] };
        // warstwa softbuffera, odwrócona i pilnująca rozmiaru okna; inne widoki nie dokładają tu swoich
        // SAFETY: lista warstw czytana w głównym wątku
        let host = unsafe { root?.sublayers() }?.firstObject()?;
        let (width, height) = size;
        let strips = (0..height).step_by(ROWS).map(|y| {
            let rows = ROWS.min(height - y);
            let layer = CALayer::new();
            layer.setAnchorPoint(CGPoint::new(0.0, 0.0));
            let at = CGPoint::new(0.0, y as f64 / scale);
            layer.setFrame(CGRect::new(at, CGSize::new(width as f64 / scale, rows as f64 / scale)));
            layer.setContentsScale(scale);
            layer.setOpaque(true);
            host.addSublayer(&layer);
            Strip { layer, rows, bufs: Vec::new() }
        }).collect();
        Some(Self { host, strips, size, scale })
    }

    /// Rysuje i oddaje tylko pasy, których dotyka zmiana.
    pub fn paint(&mut self, frame: &PreparedFrame) {
        // widok winit też jest odwrócony, a dwa odwrócenia się znoszą i pasy szłyby od dołu okna
        if !self.host.contentsAreFlipped() {
            self.host.setGeometryFlipped(!self.host.isGeometryFlipped());
        }
        let region = frame.region();
        let width = self.size.0;
        let touched = |n: usize| {
            let rows = (n * ROWS) as i32..((n + 1) * ROWS) as i32;
            region.iter().any(|(p, s)| p.y < rows.end && p.y + s.height as i32 > rows.start)
        };
        let mut dirty = Vec::new();
        for (n, strip) in self.strips.iter_mut().enumerate().filter(|(n, _)| touched(*n)) {
            let old = strip.bufs.last().cloned();
            let Some(new) = strip.turn(width).and_then(|_| strip.bufs.last()) else { continue };
            let (stride, read) = (new.bytes_per_row() / 4, IOSurfaceLockOptions::ReadOnly);
            // SAFETY: oba bufory mają ten sam wymiar, nowego nikt inny nie czyta, a zwalnia go pętla na końcu
            let px = unsafe {
                new.lock(IOSurfaceLockOptions::empty(), ptr::null_mut());
                let px = core::slice::from_raw_parts_mut(new.base_address().cast::<u32>().as_ptr(), stride * strip.rows);
                if let Some(old) = old {
                    old.lock(read, ptr::null_mut());
                    ptr::copy_nonoverlapping(old.base_address().cast().as_ptr(), px.as_mut_ptr(), px.len());
                    old.unlock(read, ptr::null_mut());
                }
                px
            };
            let buffer: &mut [SoftBufferPixel] = bytemuck::cast_slice_mut(px);
            dirty.push(Mutex::new((n * ROWS, stride, buffer)));
        }
        let next = AtomicUsize::new(0);
        let draw = || {
            while let Some(strip) = dirty.get(next.fetch_add(1, Ordering::Relaxed)) {
                let mut strip = strip.lock().unwrap_or_else(|p| p.into_inner());
                let (y0, width, buffer) = &mut *strip;
                let (y0, width) = (*y0, *width);
                let end = y0 + buffer.len() / width;
                super::pool::part(|| frame.draw(y0..end, &mut Rows { buffer, width, y0 }));
            }
        };
        super::pool::run(super::pool::needed(frame.area()), &draw, draw);
        drop(dirty);
        for (_, strip) in self.strips.iter().enumerate().filter(|(n, _)| touched(*n)) {
            let Some(new) = strip.bufs.last() else { continue };
            // SAFETY: zamknięty wyżej w tej samej klatce; IOSurface to dozwolona zawartość warstwy
            unsafe {
                new.unlock(IOSurfaceLockOptions::empty(), ptr::null_mut());
                strip.layer.setContents(Some((**new).as_ref()));
            }
        }
    }
}
