// Zenith: rysowanie pasami prosto do okna (Windows), bez bufora wielkości okna w procesie; opis w vendor/PATCHES.md.
use i_slint_renderer_software::LineBufferProvider;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

/// Wysokość pasa w wierszach: 4K × 64 × 4 B = 1 MB, a jedno BitBlt na prostokąt pasa.
const ROWS: usize = 64;

/// Kopia prostokąta okna (px fizyczne x0, y0, x1, y1) dla warstwy kompozytora nad szyną tekstu.
struct Mirror {
    id: u32,
    hwnd: isize,
    rect: [usize; 4],
    px: Vec<u32>,
    dirty: bool,
}

thread_local! {
    static MIRRORS: std::cell::RefCell<Vec<Mirror>> = const { std::cell::RefCell::new(Vec::new()) };
    static ON_MIRROR: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    /// nowe lustro nie ma pikseli, dopóki Slint nie przemaluje jego obszaru, więc następna klatka idzie w całości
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
            REPAINT.with(|f| f.set(true));
        }
    });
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

/// Wywoływane po klatce, która zmieniła któreś lustro; nie może samo wołać `on_mirror`.
pub fn on_mirror(f: impl Fn() + 'static) {
    ON_MIRROR.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

pub struct Bands {
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    width: usize,
}

impl Bands {
    pub fn new(width: usize) -> Option<Self> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(ROWS as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: DIB ma width·ROWS pikseli; DC i bitmapa żyją do Drop
        unsafe {
            let mem = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem);
                return None;
            };
            let old = SelectObject(mem, bmp.into());
            Some(Self { mem, bmp, old, bits: bits.cast(), width })
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn frame(&mut self, hwnd: HWND) -> Frame<'_> {
        // SAFETY: DC okna zwalniany w Drop ramki
        let dc = unsafe { GetDC(Some(hwnd)) };
        Frame { bands: self, hwnd, dc, y0: 0, runs: Vec::new() }
    }
}

impl Drop for Bands {
    fn drop(&mut self) {
        // SAFETY: obiekty utworzone w `new`, odłączamy bitmapę przed usunięciem
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
        }
    }
}

/// Prostokąt w pasie: kolejne wiersze z tym samym zakresem kolumn, kopiowany jednym BitBlt.
struct Run {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

pub struct Frame<'a> {
    bands: &'a mut Bands,
    hwnd: HWND,
    dc: HDC,
    y0: usize,
    runs: Vec<Run>,
}

impl Frame<'_> {
    fn flush(&mut self) {
        for r in self.runs.drain(..) {
            // SAFETY: oba DC żyją, prostokąt mieści się w pasie i w oknie
            let _ = unsafe {
                BitBlt(
                    self.dc,
                    r.x0 as i32,
                    r.y0 as i32,
                    (r.x1 - r.x0) as i32,
                    (r.y1 - r.y0) as i32,
                    Some(self.bands.mem),
                    r.x0 as i32,
                    (r.y0 - self.y0) as i32,
                    SRCCOPY,
                )
            };
        }
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        self.flush();
        // SAFETY: DC pobrany w `Bands::frame` dla tego okna
        unsafe { ReleaseDC(Some(self.hwnd), self.dc) };
        if MIRRORS.with(|m| m.borrow().iter().any(|x| x.dirty)) {
            ON_MIRROR.with(|h| {
                if let Some(f) = h.borrow().as_ref() {
                    f();
                }
            });
        }
    }
}

impl LineBufferProvider for &mut Frame<'_> {
    type TargetPixel = super::sw::SoftBufferPixel;

    fn process_line(
        &mut self,
        line: usize,
        range: core::ops::Range<usize>,
        render_fn: impl FnOnce(&mut [Self::TargetPixel]),
    ) {
        if self.runs.is_empty() {
            self.y0 = line;
        } else if line >= self.y0 + ROWS {
            self.flush();
            self.y0 = line;
        }
        let w = self.bands.width;
        // SAFETY: wiersz (line − y0) < ROWS leży w DIB pasa, a range ≤ szerokość okna = szerokość pasa
        let row = unsafe {
            std::slice::from_raw_parts_mut(
                self.bands.bits.add((line - self.y0) * w).cast::<Self::TargetPixel>(),
                w,
            )
        };
        render_fn(&mut row[range.clone()]);
        // GDI bierze alfę z DIB dosłownie, a okno bez materiału za sobą ma być nieprzezroczyste
        let hwnd = self.hwnd.0 as isize;
        if !TRANSLUCENT.with(|t| t.get()) && !OWN_ALPHA.with(|w| w.borrow().contains(&hwnd)) {
            for p in &mut row[range.clone()] {
                p.0 |= 0xff00_0000;
            }
        }
        MIRRORS.with(|m| {
            for mi in m.borrow_mut().iter_mut().filter(|x| x.hwnd == hwnd) {
                let [x0, y0, x1, y1] = mi.rect;
                let (a, b) = (range.start.max(x0), range.end.min(x1));
                if line < y0 || line >= y1 || a >= b {
                    continue;
                }
                let at = (line - y0) * (x1 - x0) + a - x0;
                for (d, s) in mi.px[at..at + b - a].iter_mut().zip(&row[a..b]) {
                    *d = s.0;
                }
                mi.dirty = true;
            }
        });
        match self.runs.iter_mut().find(|r| r.x0 == range.start && r.x1 == range.end && r.y1 == line) {
            Some(r) => r.y1 = line + 1,
            None => self.runs.push(Run { x0: range.start, x1: range.end, y0: line, y1: line + 1 }),
        }
    }
}

const _: () = assert!(size_of::<super::sw::SoftBufferPixel>() == 4);

