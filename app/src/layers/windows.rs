// Warstwy DirectComposition bez urządzenia D3D: piksele trzyma DWM (okno warstwowe), animacje liczy kompozytor.
use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionAnimation, IDCompositionDesktopDevice,
    IDCompositionRectangleClip, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ShowWindow, UpdateLayeredWindow, SW_SHOWNA, ULW_ALPHA,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

pub struct Compositor {
    dev: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
}

/// Prostokąt okna przycinający treść; to treść w środku się przesuwa, okienko stoi.
pub struct Viewport {
    visual: IDCompositionVisual2,
}

pub struct Layer {
    hwnd: HWND,
    pub visual: IDCompositionVisual2,
}

/// Odcinek ruchu: od `at` sekund przez `secs` z `from` do `to`, wygaszany (ease-out) albo liniowy.
pub struct Step {
    pub at: f64,
    pub secs: f64,
    pub from: f32,
    pub to: f32,
    pub ease: bool,
}

impl Compositor {
    pub fn new(window: HWND) -> Result<Self> {
        // SAFETY: brak urządzenia renderującego jest dozwolony; treść przychodzi z okien warstwowych
        let dev: IDCompositionDesktopDevice = unsafe { DCompositionCreateDevice2(None)? };
        // SAFETY: `window` to żywe okno tego wątku; topmost kładzie warstwy nad rysunkiem GDI
        let target = unsafe { dev.CreateTargetForHwnd(window, true)? };
        // SAFETY: urządzenie żyje, wywołania na wątku, który je utworzył
        let root = unsafe { dev.CreateVisual()? };
        // SAFETY: cel i wizual z tego samego urządzenia
        unsafe { target.SetRoot(&root)? };
        Ok(Self {
            dev,
            _target: target,
            root,
        })
    }

    pub fn viewport(&self, x: f32, y: f32, w: f32, h: f32) -> Result<Viewport> {
        // SAFETY: obiekty urządzenia używane tylko na jego wątku
        unsafe {
            let visual = self.dev.CreateVisual()?;
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(w)?;
            clip.SetBottom2(h)?;
            visual.SetClip(&clip)?;
            visual.SetOffsetX2(x)?;
            visual.SetOffsetY2(y)?;
            self.root.AddVisual(&visual, false, None)?;
            Ok(Viewport { visual })
        }
    }

    /// Warstwa z pikselami premultiplied BGRA, wiersze od góry.
    pub fn layer(&self, owner: HWND, at: &Viewport, px: &[u32], w: i32, h: i32) -> Result<Layer> {
        assert_eq!(px.len(), (w * h) as usize);
        // SAFETY: okno pomocnicze należy do tego wątku i żyje do Drop warstwy
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("Static"),
                None,
                WS_POPUP,
                0,
                0,
                w,
                h,
                Some(owner),
                None,
                None,
                None,
            )?;
            // ukryte przed użytkownikiem, ale DWM dalej trzyma jego powierzchnię
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&1i32 as *const i32).cast(), 4)?;
            upload(hwnd, px, w, h)?;
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            let surface = self.dev.CreateSurfaceFromHwnd(hwnd)?;
            let visual = self.dev.CreateVisual()?;
            visual.SetContent(&surface)?;
            at.visual.AddVisual(&visual, true, None)?;
            Ok(Layer { hwnd, visual })
        }
    }

    pub fn motion(&self, steps: &[Step]) -> Result<IDCompositionAnimation> {
        // SAFETY: animacja należy do urządzenia z tego wątku
        unsafe {
            let a = self.dev.CreateAnimation()?;
            let mut last = 0.0;
            for s in steps {
                let d = s.to - s.from;
                let t = s.secs as f32;
                // v(t) = from + d·(3u − 3u² + u³), u = t/secs: łagodne hamowanie bez przeskoku na końcu
                let (l, q, c) = if s.ease {
                    (3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t))
                } else {
                    (d / t, 0.0, 0.0)
                };
                a.AddCubic(s.at, s.from, l, q, c)?;
                a.AddCubic(s.at + s.secs, s.to, 0.0, 0.0, 0.0)?;
                last = s.to;
            }
            a.End(steps.last().map_or(0.0, |s| s.at + s.secs) + 1.0, last)?;
            Ok(a)
        }
    }

    pub fn commit(&self) -> Result<()> {
        // SAFETY: jak wyżej
        unsafe { self.dev.Commit() }
    }
}

impl Layer {
    pub fn scroll(&self, a: &IDCompositionAnimation) -> Result<()> {
        // SAFETY: wizual i animacja z tego samego urządzenia
        unsafe { self.visual.SetOffsetY(a) }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        // SAFETY: okno utworzone w `layer` na tym wątku
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn upload(hwnd: HWND, px: &[u32], w: i32, h: i32) -> Result<()> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: bufor DIB ma w·h pikseli 32-bitowych, kopiujemy dokładnie tyle; DC i bitmapa zwalniane przed wyjściem
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits.cast::<u32>(), px.len());
        let old = SelectObject(dc, bmp.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        let r = UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&SIZE { cx: w, cy: h }),
            Some(dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        r
    }
}
