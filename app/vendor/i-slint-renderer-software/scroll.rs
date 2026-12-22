// Zenith: piksele przewijanej treści trzymane między klatkami; opis w vendor/PATCHES.md.
#![allow(unsafe_code)]
use super::draw_functions::{blend_argb, blend_argb_slice};
use super::{LineBufferProvider, PhysicalRect, PremultipliedRgbaColor, TargetPixel};
use alloc::rc::Rc;
use alloc::sync::Arc;
use core::cell::{Cell, RefCell};
use i_slint_core::timers::{Timer, TimerMode};

/// Po tylu sekundach bez przewijania piksele wracają do systemu: przy 1920x1080 to ok. 6 MB.
const KEEP: core::time::Duration = core::time::Duration::from_secs(1);

/// Piksel 0xAARRGGBB z alfą premultiplikowaną, mieszany tak samo jak piksel okna.
#[repr(transparent)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LayerPixel(u32);

impl TargetPixel for LayerPixel {
    #[inline]
    fn blend(&mut self, c: PremultipliedRgbaColor) {
        let argb = u32::from_be_bytes([c.alpha, c.red, c.green, c.blue]);
        self.0 = blend_argb(self.0, argb, (u8::MAX - c.alpha) as u32);
    }
    fn blend_slice(slice: &mut [Self], color: PremultipliedRgbaColor) {
        blend_argb_slice(bytemuck::cast_slice_mut(slice), color);
    }
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self(u32::from_be_bytes([255, r, g, b]))
    }
    fn background() -> Self {
        Self(0)
    }
}

struct Pixels {
    at: *mut u32,
    len: usize,
}

// SAFETY: wątek okna przesuwa je, gdy nie trzyma ich żadna klatka, a w klatce każdy wiersz ma jeden wątek
unsafe impl Send for Pixels {}
// SAFETY: jak wyżej
unsafe impl Sync for Pixels {}

impl Pixels {
    fn new(len: usize) -> Self {
        let px = alloc::vec![0u32; len].into_boxed_slice();
        Self { at: alloc::boxed::Box::into_raw(px).cast(), len }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        let px = core::ptr::slice_from_raw_parts_mut(self.at, self.len);
        // SAFETY: wskaźnik i długość z `new`, a nikt inny już ich nie ma
        drop(unsafe { alloc::boxed::Box::from_raw(px) });
    }
}

/// Widoczny prostokąt treści; wiersze tworzą pierścień, więc przewinięcie w pionie niczego nie kopiuje.
#[derive(Clone)]
pub struct Layer {
    pub rect: PhysicalRect,
    first: usize,
    px: Arc<Pixels>,
}

impl Layer {
    fn new(rect: PhysicalRect) -> Self {
        let len = rect.width() as usize * rect.height() as usize;
        Self { rect, first: 0, px: Arc::new(Pixels::new(len)) }
    }

    fn row(&self, line: i16) -> *mut u32 {
        assert!(line >= self.rect.min_y() && line < self.rect.max_y());
        let (w, h) = (self.rect.width() as usize, self.rect.height() as usize);
        let n = ((line - self.rect.min_y()) as usize + self.first) % h;
        // SAFETY: n < h, a pikseli jest w·h
        unsafe { self.px.at.add(n * w) }
    }

    /// Wiersz ekranu `line`.
    pub fn line(&self, line: i16) -> &[u32] {
        // SAFETY: wiersz ma `width` pikseli i w tej klatce należy do wątku, który go czyta
        unsafe { core::slice::from_raw_parts(self.row(line), self.rect.width() as usize) }
    }

    fn shift(&mut self, (dx, dy): (i32, i32)) {
        let (w, h) = (self.rect.width() as usize, self.rect.height() as usize);
        self.first = (self.first as i32 - dy).rem_euclid(h as i32) as usize;
        let by = dx.unsigned_abs() as usize;
        if by == 0 || by >= w {
            return;
        }
        if Arc::strong_count(&self.px) > 1 {
            // poprzednią klatkę jeszcze maluje inny wątek
            let copy = Pixels::new(self.px.len);
            // SAFETY: oba bufory mają `len` pikseli, a nowego nikt inny nie zna
            unsafe { core::ptr::copy_nonoverlapping(self.px.at, copy.at, copy.len) };
            self.px = Arc::new(copy);
        }
        for line in self.rect.min_y()..self.rect.max_y() {
            // SAFETY: nikt inny nie trzyma tych pikseli
            let row = unsafe { core::slice::from_raw_parts_mut(self.row(line), w) };
            if dx > 0 {
                row.copy_within(..w - by, by);
            } else {
                row.copy_within(by.., 0);
            }
        }
    }
}

/// Rysowanie do warstwy, wierszami ekranu.
pub struct LayerRows<'a>(pub &'a Layer);

impl LineBufferProvider for LayerRows<'_> {
    type TargetPixel = LayerPixel;
    fn process_line(
        &mut self,
        line: usize,
        range: core::ops::Range<usize>,
        render_fn: impl FnOnce(&mut [LayerPixel]),
    ) {
        let x = self.0.rect.min_x() as usize;
        // SAFETY: wiersz ma `width` pikseli i w tej klatce pisze go tylko ten wątek
        let row = unsafe {
            let w = self.0.rect.width() as usize;
            core::slice::from_raw_parts_mut(self.0.row(line as i16).cast::<LayerPixel>(), w)
        };
        render_fn(&mut row[range.start - x..range.end - x]);
    }
}

pub struct Scroll {
    layer: Layer,
    moved: Rc<Cell<bool>>,
    _timer: Timer,
}

pub type Store = Rc<RefCell<Option<Scroll>>>;

/// Przesuwa piksele o `by` px albo zakłada puste, gdy prostokąt jest inny; `true`: są puste.
pub fn begin(store: &Store, rect: PhysicalRect, by: (i32, i32)) -> bool {
    let mut scroll = store.borrow_mut();
    if let Some(s) = scroll.as_mut().filter(|s| s.layer.rect == rect) {
        if by != (0, 0) {
            s.moved.set(true);
            s.layer.shift(by);
        }
        return false;
    }
    let moved = Rc::new(Cell::new(true));
    let timer = Timer::default();
    let (weak, seen) = (Rc::downgrade(store), moved.clone());
    timer.start(TimerMode::Repeated, KEEP, move || {
        if !seen.replace(false)
            && let Some(store) = weak.upgrade()
        {
            let old = store.borrow_mut().take();
            drop(old);
        }
    });
    *scroll = Some(Scroll { layer: Layer::new(rect), moved, _timer: timer });
    true
}

pub fn layer(store: &Store) -> Option<Layer> {
    store.borrow().as_ref().map(|s| s.layer.clone())
}

#[test]
fn a_shifted_layer_keeps_its_pixels() {
    let rect = PhysicalRect::new(euclid::point2(3, 5), euclid::size2(4, 6));
    let mut layer = Layer::new(rect);
    let put = |layer: &Layer, line: usize, x: usize, v: u32| {
        LayerRows(layer).process_line(line, x..x + 1, |p| p[0] = LayerPixel(v));
    };
    put(&layer, 7, 4, 9);
    layer.shift((1, 3));
    assert_eq!(layer.line(10), [0, 0, 9, 0]);
    layer.shift((-2, -5));
    let drawn = layer.clone();
    layer.shift((1, 0));
    assert_eq!(drawn.line(5)[..2], [9, 0], "klatka w trakcie malowania");
    assert_eq!(layer.line(5)[1..3], [9, 0]);
    layer.shift((-1, 0));
    // odsłonięte piksele trzymają stare wartości, bo i tak są do narysowania
    assert_eq!(layer.line(5)[..2], [9, 0]);
}
