// Zenith: rysowanie pasami prosto do okna (Windows), bez bufora wielkości okna w procesie; opis w vendor/PATCHES.md.
use i_slint_renderer_software::LineBufferProvider;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

/// Wysokość pasa w wierszach: 4K × 64 × 4 B = 1 MB, a jedno BitBlt na prostokąt pasa.
const ROWS: usize = 64;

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
        // GDI bierze kanał alfa z DIB dosłownie; okno jest nieprzezroczyste, więc ustawiamy pełne krycie
        for p in &mut row[range.clone()] {
            p.0 |= 0xff00_0000;
        }
        match self.runs.iter_mut().find(|r| r.x0 == range.start && r.x1 == range.end && r.y1 == line) {
            Some(r) => r.y1 = line + 1,
            None => self.runs.push(Run { x0: range.start, x1: range.end, y0: line, y1: line + 1 }),
        }
    }
}

const _: () = assert!(size_of::<super::sw::SoftBufferPixel>() == 4);

