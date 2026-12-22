// Warstwy DirectComposition bez urządzenia D3D: piksele trzyma DWM (okno warstwowe), animacje liczy kompozytor.
use super::motion::{cubics, Cubic, Step};
use windows::core::{w, IUnknown, Interface, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionAnimation, DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, IDCompositionDesktopDevice,
    IDCompositionRectangleClip, IDCompositionScaleTransform, IDCompositionTarget,
    IDCompositionVisual2, IDCompositionVisual3,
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
    /// nakładki (menu, okna modalne) zawsze nad treścią `root`, np. nad szyną tekstu
    top: IDCompositionVisual2,
}

thread_local! {
    static SHARED: std::cell::RefCell<Option<std::rc::Rc<Compositor>>> = const { std::cell::RefCell::new(None) };
}

/// Jeden kompozytor na okno: system pozwala tylko na jeden cel topmost dla okna.
pub fn shared(window: HWND) -> Result<std::rc::Rc<Compositor>> {
    if let Some(c) = SHARED.with(|s| s.borrow().clone()) {
        return Ok(c);
    }
    let c = std::rc::Rc::new(Compositor::new(window)?);
    SHARED.with(|s| *s.borrow_mut() = Some(c.clone()));
    Ok(c)
}

/// Kompozytor, jeśli już powstał; commit bez niego nie ma czego wysłać.
pub fn existing() -> Option<std::rc::Rc<Compositor>> {
    SHARED.with(|s| s.borrow().clone())
}

/// Węzeł drzewa: grupa albo warstwa z pikselami; położenie, krycie i skalę animuje kompozytor bez udziału procesu.
pub struct Node {
    visual: IDCompositionVisual2,
    scale: Option<IDCompositionScaleTransform>,
    /// okno warstwowe z pikselami; None dla grupy
    hwnd: Option<HWND>,
    // bez odpięcia od rodzica porzucony węzeł zostaje w drzewie i dalej się wyświetla
    parent: IDCompositionVisual2,
    /// powierzchnia okna warstwowego, którą `alias` pokazuje w kolejnych miejscach
    surface: Option<IUnknown>,
}

impl Compositor {
    pub fn new(window: HWND) -> Result<Self> {
        // SAFETY: brak urządzenia renderującego jest dozwolony; treść przychodzi z okien warstwowych
        let dev: IDCompositionDesktopDevice = unsafe { DCompositionCreateDevice2(None)? };
        // SAFETY: `window` to żywe okno tego wątku; topmost kładzie warstwy nad rysunkiem okna
        let target = unsafe { dev.CreateTargetForHwnd(window, true)? };
        // SAFETY: urządzenie żyje, wywołania na wątku, który je utworzył; `top` jawnie nad `root`
        let (root, top) = unsafe {
            let base = dev.CreateVisual()?;
            let root = dev.CreateVisual()?;
            let top = dev.CreateVisual()?;
            base.AddVisual(&root, false, None)?;
            base.AddVisual(&top, true, &root)?;
            target.SetRoot(&base)?;
            (root, top)
        };
        Ok(Self {
            dev,
            _target: target,
            root,
            top,
        })
    }

    fn attach(
        &self,
        parent: Option<&Node>,
        visual: &IDCompositionVisual2,
    ) -> Result<IDCompositionVisual2> {
        let parent = parent.map_or(&self.root, |p| &p.visual);
        // SAFETY: oba wizuale z tego urządzenia; insertAbove bez referencji kładzie nowy pod całe rodzeństwo
        unsafe { parent.AddVisual(visual, true, None)? };
        Ok(parent.clone())
    }

    /// Jak `attach`, ale zaraz nad `over` (rysowany tuż po nim), niezależnie od reszty rodzeństwa.
    fn attach_over(&self, parent: &Node, visual: &IDCompositionVisual2, over: &Node) -> Result<()> {
        // SAFETY: wizuale z tego urządzenia, `over` jest dzieckiem `parent`
        unsafe { parent.visual.AddVisual(visual, true, &over.visual) }
    }

    /// Grupa nakładek nad całą treścią kompozytora; nowsza leży nad starszymi (menu nad szufladą kolejki).
    pub fn overlay(&self) -> Result<Node> {
        // SAFETY: wizual z tego urządzenia, `top` żyje razem z kompozytorem; insertAbove = false bez
        // referencji kładzie go nad całym rodzeństwem
        unsafe {
            let visual = self.dev.CreateVisual()?;
            self.top.AddVisual(&visual, false, None)?;
            Ok(Node {
                visual,
                scale: None,
                hwnd: None,
                parent: self.top.clone(),
                surface: None,
            })
        }
    }

    /// Treść pod nakładkami (szyna tekstu) przycięta od strony szuflady do `edge` px okna albo do krawędzi z `slide`.
    pub fn clip_content(&self, edge: f32, slide: Option<&IDCompositionAnimation>) -> Result<()> {
        // SAFETY: jak w `group`
        unsafe {
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(-1e6)?;
            clip.SetRight2(1e6)?;
            clip.SetTop2(-1e6)?;
            match (slide, i_slint_core::mirrored()) {
                (Some(a), false) => clip.SetRight(a)?,
                (Some(a), true) => clip.SetLeft(a)?,
                (None, false) => clip.SetRight2(edge)?,
                (None, true) => clip.SetLeft2(edge)?,
            }
            clip.SetBottom2(1e6)?;
            self.root.SetClip(&clip)
        }
    }

    /// Krycie całej treści pod nakładkami; tło szuflady kolejki przyciemnia też szynę tekstu.
    pub fn fade_content(&self, a: &IDCompositionAnimation) -> Result<()> {
        let v: IDCompositionVisual3 = self.root.cast()?;
        // SAFETY: wizual i animacja z tego urządzenia
        unsafe { v.SetOpacity(a) }
    }

    pub fn content_opacity(&self, o: f32) -> Result<()> {
        let v: IDCompositionVisual3 = self.root.cast()?;
        // SAFETY: jak wyżej
        unsafe { v.SetOpacity2(o) }
    }

    pub fn group(&self, parent: Option<&Node>) -> Result<Node> {
        // SAFETY: obiekty urządzenia używane tylko na jego wątku
        let visual = unsafe { self.dev.CreateVisual()? };
        let parent = self.attach(parent, &visual)?;
        Ok(Node {
            visual,
            scale: None,
            hwnd: None,
            parent,
            surface: None,
        })
    }

    /// Grupa zaraz nad `over` (dzieckiem `parent`).
    pub fn group_over(&self, parent: &Node, over: &Node) -> Result<Node> {
        // SAFETY: jak w `group`
        let visual = unsafe { self.dev.CreateVisual()? };
        self.attach_over(parent, &visual, over)?;
        Ok(Node {
            visual,
            scale: None,
            hwnd: None,
            parent: parent.visual.clone(),
            surface: None,
        })
    }

    /// Te same piksele co warstwa `of` w innym miejscu drzewa, bez drugiej kopii; z `over` leży zaraz nad nim.
    pub fn alias(&self, parent: &Node, of: &Node, over: Option<&Node>) -> Result<Node> {
        // SAFETY: jak w `group`; powierzchnia z tego urządzenia
        let visual = unsafe { self.dev.CreateVisual()? };
        if let Some(surface) = &of.surface {
            // SAFETY: powierzchnia i wizual z tego urządzenia
            unsafe { visual.SetContent(surface)? };
        }
        match over {
            Some(o) => self.attach_over(parent, &visual, o)?,
            None => {
                self.attach(Some(parent), &visual)?;
            }
        }
        Ok(Node {
            visual,
            scale: None,
            hwnd: None,
            parent: parent.visual.clone(),
            surface: of.surface.clone(),
        })
    }

    /// Animacja z gotowych odcinków; po `end_at` sekundach wartość stoi na `end`.
    pub fn curve(&self, parts: &[Cubic], end_at: f64, end: f32) -> Result<IDCompositionAnimation> {
        // SAFETY: jak w `motion`
        unsafe {
            let a = self.dev.CreateAnimation()?;
            for c in parts {
                a.AddCubic(c.at, c.a, c.b, c.c, c.d)?;
            }
            a.End(end_at, end)?;
            Ok(a)
        }
    }

    /// Przycina węzeł do prostokąta w jego własnych współrzędnych.
    pub fn clip(&self, node: &Node, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        // SAFETY: jak w `group`
        unsafe {
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(x)?;
            clip.SetTop2(y)?;
            clip.SetRight2(x + w)?;
            clip.SetBottom2(y + h)?;
            node.visual.SetClip(&clip)
        }
    }

    /// Przycięcie z zaokrąglonymi rogami o promieniu `r` (okładka ma border-radius).
    pub fn clip_round(&self, node: &Node, w: f32, h: f32, r: f32) -> Result<()> {
        // SAFETY: jak w `group`
        unsafe {
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(w)?;
            clip.SetBottom2(h)?;
            clip.SetTopLeftRadiusX2(r)?;
            clip.SetTopLeftRadiusY2(r)?;
            clip.SetTopRightRadiusX2(r)?;
            clip.SetTopRightRadiusY2(r)?;
            clip.SetBottomLeftRadiusX2(r)?;
            clip.SetBottomLeftRadiusY2(r)?;
            clip.SetBottomRightRadiusX2(r)?;
            clip.SetBottomRightRadiusY2(r)?;
            node.visual.SetClip(&clip)
        }
    }

    /// Warstwa z pikselami premultiplied BGRA, wiersze od góry.
    pub fn layer(
        &self,
        owner: HWND,
        parent: Option<&Node>,
        px: &[u32],
        w: i32,
        h: i32,
    ) -> Result<Node> {
        assert_eq!(px.len(), (w * h) as usize);
        // SAFETY: okno pomocnicze należy do tego wątku i żyje do Drop węzła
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
            let parent = match self.attach(parent, &visual) {
                Ok(p) => p,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            let node = Node {
                visual,
                scale: None,
                hwnd: Some(hwnd),
                parent,
                surface: Some(surface),
            };
            Ok(node)
        }
    }

    pub fn motion(&self, steps: &[Step]) -> Result<IDCompositionAnimation> {
        // SAFETY: animacja należy do urządzenia z tego wątku
        unsafe {
            let a = self.dev.CreateAnimation()?;
            for c in cubics(steps) {
                a.AddCubic(c.at, c.a, c.b, c.c, c.d)?;
            }
            let end = steps.iter().map(|s| s.at + s.secs).fold(0.0, f64::max);
            a.End(end + 1.0, steps.last().map_or(0.0, |s| s.to))?;
            Ok(a)
        }
    }

    /// Skala węzła wokół punktu (cx, cy) w jego współrzędnych; tworzona przy pierwszym użyciu.
    pub fn scale(
        &self,
        node: &mut Node,
        cx: f32,
        cy: f32,
        a: &IDCompositionAnimation,
    ) -> Result<()> {
        // SAFETY: transformacja, węzeł i animacja z tego urządzenia
        unsafe {
            if node.scale.is_none() {
                let t = self.dev.CreateScaleTransform()?;
                node.visual.SetTransform(&t)?;
                node.scale = Some(t);
            }
            let t = node.scale.as_ref().expect("ustawiona wyżej");
            t.SetCenterX2(cx)?;
            t.SetCenterY2(cy)?;
            t.SetScaleX(a)?;
            t.SetScaleY(a)
        }
    }

    /// Stała skala, np. warstwa narysowana w mniejszej rozdzielczości i powiększana przez kompozytor.
    /// Stała skala od lewego górnego rogu, wygładzana dwuliniowo (domyślnie kompozytor bierze najbliższy piksel).
    pub fn scale_fixed(&self, node: &mut Node, s: f32) -> Result<()> {
        // SAFETY: jak w `scale`
        unsafe {
            if let Some(t) = &node.scale {
                t.SetScaleX2(s)?;
                return t.SetScaleY2(s);
            }
            let t = self.dev.CreateScaleTransform()?;
            t.SetScaleX2(s)?;
            t.SetScaleY2(s)?;
            node.visual.SetTransform(&t)?;
            node.visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            node.scale = Some(t);
        }
        Ok(())
    }

    pub fn commit(&self) -> Result<()> {
        // SAFETY: jak wyżej
        unsafe { self.dev.Commit() }
    }
}

impl Node {
    pub fn place(&self, x: f32, y: f32) -> Result<()> {
        // SAFETY: wizual z urządzenia tego wątku
        unsafe {
            self.visual.SetOffsetX2(x)?;
            self.visual.SetOffsetY2(y)
        }
    }

    pub fn move_y(&self, a: &IDCompositionAnimation) -> Result<()> {
        // SAFETY: wizual i animacja z tego samego urządzenia
        unsafe { self.visual.SetOffsetY(a) }
    }

    pub fn move_x(&self, a: &IDCompositionAnimation) -> Result<()> {
        // SAFETY: jak wyżej
        unsafe { self.visual.SetOffsetX(a) }
    }

    /// Krycie wymaga IDCompositionVisual3 (Windows 10); na starszym węzeł zostaje w pełni kryjący.
    pub fn fade(&self, a: &IDCompositionAnimation) -> Result<()> {
        let v: IDCompositionVisual3 = self.visual.cast()?;
        // SAFETY: jak wyżej
        unsafe { v.SetOpacity(a) }
    }

    pub fn set_opacity(&self, o: f32) -> Result<()> {
        let v: IDCompositionVisual3 = self.visual.cast()?;
        // SAFETY: jak wyżej
        unsafe { v.SetOpacity2(o) }
    }

    /// Nowe piksele tej samej warstwy; rozmiar może się zmienić.
    pub fn update(&self, px: &[u32], w: i32, h: i32) -> Result<()> {
        assert_eq!(px.len(), (w * h) as usize);
        match self.hwnd {
            Some(hwnd) => upload(hwnd, px, w, h),
            None => Ok(()),
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // SAFETY: wizual i rodzic z urządzenia tego wątku; zmiana wchodzi przy następnym commit
        let _ = unsafe { self.parent.RemoveVisual(&self.visual) };
        if let Some(hwnd) = self.hwnd {
            // SAFETY: okno utworzone w `layer` na tym wątku
            let _ = unsafe { DestroyWindow(hwnd) };
        }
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
