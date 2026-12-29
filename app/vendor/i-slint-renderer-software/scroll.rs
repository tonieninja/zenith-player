// Zenith: piksele przewijanej treści trzymane między klatkami; opis w vendor/PATCHES.md.
#![allow(unsafe_code)]
use super::draw_functions::{blend_argb, blend_argb_ramp, blend_argb_slice};
use super::{LineBufferProvider, PhysicalRect, PhysicalRegion, PremultipliedRgbaColor, TargetPixel};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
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
    fn blend_ramp(slice: &mut [Self], from: [u32; 4], step: [u32; 4]) -> bool {
        blend_argb_ramp(bytemuck::cast_slice_mut(slice), from, step);
        true
    }
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self(u32::from_be_bytes([255, r, g, b]))
    }
    fn background() -> Self {
        Self(0)
    }
}

/// Po tylu wierszy ma wspólne zmienione bloki; pojedyncze wiersze dawałyby tysiące prostokątów do skopiowania.
const GROUP: usize = 8;

/// Najdłuższa przerwa w blokach, którą taniej narysować (poniżej 1 µs), niż oddać GDI osobny prostokąt (2 µs).
const GAP: usize = 8;

/// Zapełnia przerwy do `GAP` bloków; 128 bitów, bo najwyższe bloki wychodzą po drodze poza 64.
fn close(bits: u64) -> u64 {
    let wide = (0..GAP).fold(bits as u128, |b, _| b | (b << 1));
    (0..GAP).fold(wide, |b, _| b & (b >> 1)) as u64
}

/// Bity bloków, na które wiersz warstwy dzieli się w poziomie.
type Blocks = AtomicU64;

struct Pixels {
    at: *mut u32,
    len: usize,
    /// bloki każdego wiersza pierścienia, w których coś jest; puste tło nie zmienia się przy przewijaniu
    filled: Box<[Blocks]>,
}

// SAFETY: wątek okna przesuwa je, gdy nie trzyma ich żadna klatka, a w klatce każdy wiersz ma jeden wątek
unsafe impl Send for Pixels {}
// SAFETY: jak wyżej
unsafe impl Sync for Pixels {}

impl Pixels {
    fn new(len: usize, rows: usize) -> Self {
        let px = alloc::vec![0u32; len].into_boxed_slice();
        Self { at: Box::into_raw(px).cast(), len, filled: blocks(rows) }
    }
}

fn blocks<T: FromIterator<Blocks>>(rows: usize) -> T {
    (0..rows).map(|_| Blocks::new(0)).collect()
}

impl Drop for Pixels {
    fn drop(&mut self) {
        let px = core::ptr::slice_from_raw_parts_mut(self.at, self.len);
        // SAFETY: wskaźnik i długość z `new`, a nikt inny już ich nie ma
        drop(unsafe { Box::from_raw(px) });
    }
}

/// Widoczny prostokąt treści; wiersze tworzą pierścień, więc przewinięcie w pionie niczego nie kopiuje.
#[derive(Clone)]
pub struct Layer {
    pub rect: PhysicalRect,
    first: usize,
    px: Arc<Pixels>,
    /// bloki wierszy ekranu zajęte przez treść, którą okno teraz pokazuje
    shown: Arc<[Blocks]>,
    /// ile pikseli zmieniła ostatnia klatka
    changed: Arc<AtomicUsize>,
    /// o ile wierszy treść przesunęła się w tej klatce; `None`: także w bok
    down: Option<i32>,
}

impl Layer {
    fn new(rect: PhysicalRect) -> Self {
        let (w, h) = (rect.width() as usize, rect.height() as usize);
        Self { rect, first: 0, px: Arc::new(Pixels::new(w * h, h)), shown: blocks(h), changed: Arc::default(), down: None }
    }

    /// Miejsce wiersza ekranu `line` w pierścieniu.
    fn index(&self, line: i16) -> usize {
        assert!(line >= self.rect.min_y() && line < self.rect.max_y());
        ((line - self.rect.min_y()) as usize + self.first) % self.rect.height() as usize
    }

    fn row(&self, line: i16) -> *mut u32 {
        // SAFETY: indeks jest mniejszy od wysokości, a pikseli jest w·h
        unsafe { self.px.at.add(self.index(line) * self.rect.width() as usize) }
    }

    /// Szerokość bloku w pikselach.
    fn block(&self) -> usize {
        (self.rect.width() as usize).div_ceil(u64::BITS as usize)
    }

    /// Bloki, na które zachodzą kolumny ekranu [x0, x1).
    fn over(&self, x0: i16, x1: i16) -> u64 {
        let at = |x: i16| (x - self.rect.min_x()) as usize / self.block();
        let (first, last) = (at(x0.max(self.rect.min_x())), at(x1.min(self.rect.max_x()) - 1));
        (u64::MAX >> (63 - (last - first))) << first
    }

    /// Zapisuje, które bloki narysowanych właśnie kolumn `range` wiersza `line` nie są puste.
    fn note(&self, line: i16, range: core::ops::Range<usize>) {
        let filled = &self.px.filled[self.index(line)];
        let mut bits = filled.load(Relaxed);
        let (first, end) = (range.start / self.block(), range.end.div_ceil(self.block()));
        for (n, px) in self.line(line).chunks(self.block()).enumerate().take(end).skip(first) {
            let some = px.iter().fold(0, |all, p| all | p) != 0;
            bits = (bits & !(1u64 << n)) | (u64::from(some) << n);
        }
        filled.store(bits, Relaxed);
    }

    /// Bloki wiersza ekranu `line`, których piksele ta klatka mogła zmienić; `dirty` to narysowane od nowa,
    /// a `known` nie wymagają porównania. Woła się raz na klatkę, bo zapamiętuje pokazaną treść.
    fn changed(&self, line: i16, dirty: &PhysicalRegion, known: u64) -> u64 {
        let on = |line: i16| dirty.iter_box().filter(move |b| b.y_range().contains(&line));
        let now = self.px.filled[self.index(line)].load(Relaxed);
        let was = self.shown[(line - self.rect.min_y()) as usize].swap(now, Relaxed);
        let drawn = on(line).fold(0, |all, b| all | self.over(b.min.x, b.max.x));
        let mut bits = (now | was) & !drawn;
        // jednolite tło kart jest takie samo jak wiersz, który był tu przed przesunięciem
        let old = self.down.map(|d| line as i32 + d).filter(|y| self.rect.y_range().contains(&(*y as i16)));
        if let Some(old) = old.map(|y| y as i16).filter(|y| on(*y).next().is_none()) {
            let (new, old) = (self.line(line), self.line(old));
            let mut left = now & was & bits & !known;
            while left != 0 {
                let n = left.trailing_zeros() as usize;
                let range = n * self.block()..((n + 1) * self.block()).min(new.len());
                if new[range.clone()] == old[range] {
                    bits &= !(1u64 << n);
                }
                left &= left - 1;
            }
        }
        bits | drawn
    }

    /// Zmienione bloki wierszy ekranu `rows`; `dirty` jak w `changed`.
    pub fn moved(&self, rows: core::ops::Range<i16>, dirty: &PhysicalRegion) -> Moved {
        let (y0, y1) = (rows.start.max(self.rect.min_y()), rows.end.min(self.rect.max_y()));
        let group = |y: i16| {
            let lines = y..(y + GROUP as i16).min(y1);
            let bits = lines.fold(0, |all, line| all | self.changed(line, dirty, all));
            close(bits)
        };
        let groups: Vec<u64> = (y0..y1).step_by(GROUP).map(group).collect();
        let changed: usize = groups.iter().map(|g| g.count_ones() as usize).sum();
        self.changed.fetch_add(changed * self.block() * GROUP, Relaxed);
        Moved { x0: self.rect.min_x(), x1: self.rect.max_x(), y0, y1, block: self.block() as i32, groups }
    }

    /// Ile pikseli może zmienić przesunięcie, sądząc po poprzedniej klatce; pytać raz na klatkę.
    pub fn area(&self) -> usize {
        match self.changed.swap(0, Relaxed) {
            0 => self.px.len,
            changed => changed,
        }
    }

    /// Wiersz ekranu `line`.
    pub fn line(&self, line: i16) -> &[u32] {
        // SAFETY: wiersz ma `width` pikseli i w tej klatce należy do wątku, który go czyta
        unsafe { core::slice::from_raw_parts(self.row(line), self.rect.width() as usize) }
    }

    fn shift(&mut self, (dx, dy): (i32, i32)) {
        let (w, h) = (self.rect.width() as usize, self.rect.height() as usize);
        self.first = (self.first as i32 - dy).rem_euclid(h as i32) as usize;
        self.down = (dx == 0).then_some(dy);
        let by = dx.unsigned_abs() as usize;
        if by == 0 || by >= w {
            return;
        }
        if Arc::strong_count(&self.px) > 1 {
            // poprzednią klatkę jeszcze maluje inny wątek
            let copy = Pixels::new(self.px.len, h);
            // SAFETY: oba bufory mają `len` pikseli, a nowego nikt inny nie zna
            unsafe { core::ptr::copy_nonoverlapping(self.px.at, copy.at, copy.len) };
            self.px = Arc::new(copy);
        }
        // po ruchu w bok bloki się nie zgadzają, więc każdy uchodzi za zajęty
        let all = self.over(self.rect.min_x(), self.rect.max_x());
        self.px.filled.iter().for_each(|f| f.store(all, Relaxed));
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
        let range = range.start - x..range.end - x;
        render_fn(&mut row[range.clone()]);
        self.0.note(line as i16, range);
    }
}

/// Zmienione bloki kolejnych grup wierszy, licząc od `y0`.
pub struct Moved {
    x0: i16,
    x1: i16,
    y0: i16,
    y1: i16,
    block: i32,
    groups: Vec<u64>,
}

impl Moved {
    /// Dokłada zmienione kolumny wiersza `line` i podaje wiersz, przed którym się nie zmieniają.
    pub fn add_ranges(&self, line: i16, ranges: &mut Vec<core::ops::Range<i16>>) -> Option<i16> {
        if line < self.y0 || line >= self.y1 {
            return (line < self.y0 && self.y0 < self.y1).then_some(self.y0);
        }
        let n = (line - self.y0) as usize / GROUP;
        let x = |n: u32| (self.x0 as i32 + n as i32 * self.block).min(self.x1 as i32) as i16;
        let mut bits = self.groups[n];
        while bits != 0 {
            let start = bits.trailing_zeros();
            let end = start + (bits >> start).trailing_ones();
            super::insert_range(ranges, x(start)..x(end));
            bits &= u64::MAX.checked_shl(end).unwrap_or(0);
        }
        Some((self.y0 + ((n + 1) * GROUP) as i16).min(self.y1))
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
        s.layer.down = Some(0);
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

#[test]
fn only_short_gaps_are_closed() {
    assert_eq!(close(1 | (1 << 9)), 0x3ff);
    assert_eq!(close(1 | (1 << 10)), 1 | (1 << 10));
    assert_eq!(close((1 << 55) | (1 << 63)), 0x1ff << 55);
}

#[test]
fn every_changed_pixel_is_drawn_again() {
    let (x0, y0, w, h) = (3i16, 5i16, 130i16, 50i16);
    let mut layer = Layer::new(PhysicalRect::new(euclid::point2(x0, y0), euclid::size2(w, h)));
    let mut n = 7u32;
    let mut next = |below: i32| {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (n >> 8) as i32 % below
    };
    let (mut screen, mut kept) = (alloc::vec![0u32; w as usize * h as usize], 0);
    for step in 0..600 {
        let (dx, dy) = (if step % 9 == 8 { next(5) - 2 } else { 0 }, next(13) - 6);
        layer.shift((dx, dy));
        // odsłonięte brzegi i przypadkowy prostokąt rysują się od nowa, jak w `begin_scroll_layer`
        let mut dirty = PhysicalRegion::default();
        let (x, y) = (next(w as i32 - 9) as i16, next(h as i32 - 9) as i16);
        let edge = if dy > 0 { [0, 0, w, dy as i16] } else { [0, h + dy as i16, w, h] };
        let side = if dx > 0 { [0, 0, dx as i16, h] } else { [w + dx as i16, 0, w, h] };
        for [a, b, c, d] in [edge, side, [x, y, x + 9, y + 9]].into_iter().filter(|r| r[0] < r[2] && r[1] < r[3]) {
            let corner = |x, y| euclid::point2(x0 + x, y0 + y);
            dirty.rectangles[dirty.count] = euclid::Box2D::new(corner(a, b), corner(c, d));
            dirty.count += 1;
        }
        let kind = next(4);
        for b in dirty.iter_box() {
            for line in b.y_range() {
                LayerRows(&layer).process_line(line as usize, b.min.x as usize..b.max.x as usize, |row| {
                    row.fill_with(|| LayerPixel([0, 0, 0x4020_2020, next(9) as u32][kind as usize]));
                });
            }
        }
        for band in (0..y0 + h + 20).step_by(16) {
            let moved = layer.moved(band..band + 16, &dirty);
            for line in (band..band + 16).filter(|l| (y0..y0 + h).contains(l)) {
                let mut ranges = Vec::new();
                moved.add_ranges(line, &mut ranges);
                let shown = &mut screen[(line - y0) as usize * w as usize..][..w as usize];
                for (x, (shown, now)) in shown.iter_mut().zip(layer.line(line)).enumerate() {
                    let drawn = ranges.iter().any(|r| r.contains(&(x0 + x as i16)));
                    assert!(drawn || shown == now, "krok {step}, wiersz {line}, kolumna {x}");
                    kept += usize::from(!drawn);
                    *shown = *now;
                }
            }
        }
    }
    assert!(kept > screen.len() * 30, "za mało zostaje bez rysowania: {kept}");
}
