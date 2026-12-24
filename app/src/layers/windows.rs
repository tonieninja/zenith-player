use super::motion::{cubics, Cubic, Ease, Step};
use windows::core::{w, IUnknown, Interface, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionAnimation, DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR,
    DCOMPOSITION_BORDER_MODE_SOFT, IDCompositionDesktopDevice,
    IDCompositionRectangleClip, IDCompositionScaleTransform, IDCompositionTarget,
    IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject, ValidateRect,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetLayeredWindowAttributes, ShowWindow, UpdateLayeredWindow, LWA_ALPHA, SW_SHOWNA, ULW_ALPHA,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

pub struct Compositor {
    dev: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    under: IDCompositionVisual2,
    top: IDCompositionVisual2,
}

thread_local! {
    static SHARED: std::cell::RefCell<Option<std::rc::Rc<Compositor>>> = const { std::cell::RefCell::new(None) };
    static CONTENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BEHIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_behind(on: bool) {
    BEHIND.set(on);
}

pub fn set_still(on: bool) {
    STILL.set(on);
}

pub fn shared(window: HWND) -> Result<std::rc::Rc<Compositor>> {
    let first = !CONTENT.replace(true);
    let c = for_veil(window)?;
    if first && BEHIND.get() {
        c.content_opacity(0.0)?;
    }
    Ok(c)
}

pub fn for_veil(window: HWND) -> Result<std::rc::Rc<Compositor>> {
    if let Some(c) = SHARED.with(|s| s.borrow().clone()) {
        return Ok(c);
    }
    let c = std::rc::Rc::new(Compositor::new(window)?);
    SHARED.with(|s| *s.borrow_mut() = Some(c.clone()));
    Ok(c)
}

pub fn existing() -> Option<std::rc::Rc<Compositor>> {
    SHARED.with(|s| s.borrow().clone()).filter(|_| CONTENT.get())
}

pub struct Node {
    visual: IDCompositionVisual2,
    scale: Option<IDCompositionScaleTransform>,
    hwnd: Option<HWND>,
    parent: IDCompositionVisual2,
    surface: Option<IUnknown>,
}

impl Compositor {
    pub fn new(window: HWND) -> Result<Self> {
        // SAFETY: brak urządzenia renderującego jest dozwolony
        let dev: IDCompositionDesktopDevice = unsafe { DCompositionCreateDevice2(None)? };
        // SAFETY: `window` to żywe okno tego wątku
        let target = unsafe { dev.CreateTargetForHwnd(window, true)? };
        // SAFETY: urządzenie żyje, wywołania na wątku, który je utworzył
        let (under, root, top) = unsafe {
            let base = dev.CreateVisual()?;
            let under = dev.CreateVisual()?;
            let root = dev.CreateVisual()?;
            let top = dev.CreateVisual()?;
            base.AddVisual(&under, false, None)?;
            base.AddVisual(&root, true, &under)?;
            base.AddVisual(&top, true, &root)?;
            target.SetRoot(&base)?;
            (under, root, top)
        };
        Ok(Self {
            dev,
            _target: target,
            root,
            under,
            top,
        })
    }

    fn attach(
        &self,
        parent: Option<&Node>,
        visual: &IDCompositionVisual2,
    ) -> Result<IDCompositionVisual2> {
        let parent = parent.map_or(&self.root, |p| &p.visual);
        // SAFETY: oba wizuale z tego urządzenia
        unsafe { parent.AddVisual(visual, true, None)? };
        Ok(parent.clone())
    }

    fn attach_over(&self, parent: &Node, visual: &IDCompositionVisual2, over: &Node) -> Result<()> {
        // SAFETY: wizuale z tego urządzenia, `over` jest dzieckiem `parent`
        unsafe { parent.visual.AddVisual(visual, true, &over.visual) }
    }

    pub fn overlay(&self) -> Result<Node> {
        self.group_in(&self.top)
    }

    pub fn front(&self) -> Result<Node> {
        self.group_in(&self.root)
    }

    pub fn veil(&self) -> Result<Node> {
        self.group_in(&self.under)
    }

    pub fn veil_under(&self) -> Result<Node> {
        // SAFETY: jak w `attach`, tylko w grupie zasłon
        let visual = unsafe {
            let visual = self.dev.CreateVisual()?;
            self.under.AddVisual(&visual, true, None)?;
            visual
        };
        Ok(Node { visual, scale: None, hwnd: None, parent: self.under.clone(), surface: None })
    }

    fn group_in(&self, parent: &IDCompositionVisual2) -> Result<Node> {
        // SAFETY: wizual z tego urządzenia, `parent` żyje razem z kompozytorem
        unsafe {
            let visual = self.dev.CreateVisual()?;
            parent.AddVisual(&visual, false, None)?;
            Ok(Node {
                visual,
                scale: None,
                hwnd: None,
                parent: parent.clone(),
                surface: None,
            })
        }
    }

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

    pub fn alias(&self, parent: &Node, of: &Node, over: Option<&Node>) -> Result<Node> {
        // SAFETY: jak w `group`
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
            node.visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            node.visual.SetClip(&clip)
        }
    }

    pub fn clip_top(&self, node: &Node, w: f32, h: f32, r: f32) -> Result<TopClip> {
        // SAFETY: jak w `group`
        unsafe {
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(h)?;
            clip.SetRight2(w)?;
            clip.SetBottom2(h)?;
            clip.SetTopLeftRadiusX2(r)?;
            clip.SetTopLeftRadiusY2(r)?;
            clip.SetTopRightRadiusX2(r)?;
            clip.SetTopRightRadiusY2(r)?;
            node.visual.SetClip(&clip)?;
            Ok(TopClip(clip))
        }
    }

    pub fn clip_right(&self, node: &Node, h: f32) -> Result<RightClip> {
        // SAFETY: jak w `group`
        unsafe {
            let clip: IDCompositionRectangleClip = self.dev.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(0.0)?;
            clip.SetBottom2(h)?;
            node.visual.SetClip(&clip)?;
            Ok(RightClip(clip))
        }
    }

    pub fn layer(
        &self,
        owner: HWND,
        parent: Option<&Node>,
        px: &[u32],
        w: i32,
        h: i32,
    ) -> Result<Node> {
        self.layer_with(owner, parent, w, h, |hwnd| upload(hwnd, px, w, h))
    }

    pub fn shot(&self, owner: HWND, parent: &Node, [x0, y0, x1, y1]: [usize; 4]) -> Result<Node> {
        let (w, h) = ((x1 - x0) as i32, (y1 - y0) as i32);
        i_slint_backend_winit::finish_frame();
        self.layer_with(owner, Some(parent), w, h, |hwnd| {
            // SAFETY: oba okna żyją, a ich DC wracają do systemu przed wyjściem
            unsafe {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                let _ = ShowWindow(hwnd, SW_SHOWNA);
                let (from, to) = (GetDC(Some(owner)), GetDC(Some(hwnd)));
                let copied = BitBlt(to, 0, 0, w, h, Some(from), x0 as i32, y0 as i32, SRCCOPY);
                ReleaseDC(Some(hwnd), to);
                ReleaseDC(Some(owner), from);
                let _ = ValidateRect(Some(hwnd), None);
                let _ = GdiFlush();
                copied
            }
        })
    }

    fn layer_with(
        &self,
        owner: HWND,
        parent: Option<&Node>,
        w: i32,
        h: i32,
        fill: impl FnOnce(HWND) -> Result<()>,
    ) -> Result<Node> {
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
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&1i32 as *const i32).cast(), 4)?;
            if let Err(e) = fill(hwnd) {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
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
        let last = steps.last().filter(|_| STILL.get());
        let last = last.map(|s| Step { at: 0.0, secs: 0.0, from: s.to, to: s.to, ease: Ease::Linear });
        let steps = last.as_ref().map_or(steps, std::slice::from_ref);
        // SAFETY: animacja należy do urządzenia z tego wątku
        unsafe {
            let a = self.dev.CreateAnimation()?;
            for c in cubics(steps) {
                a.AddCubic(c.at, c.a, c.b, c.c, c.d)?;
            }
            let end = steps.iter().map(|s| s.at + s.secs).fold(0.0, f64::max);
            a.End(end + 0.05, steps.last().map_or(0.0, |s| s.to))?;
            Ok(a)
        }
    }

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

    pub fn wait(&self) -> Result<()> {
        // SAFETY: jak wyżej
        unsafe { self.dev.WaitForCommitCompletion() }
    }
}

pub struct TopClip(IDCompositionRectangleClip);

impl TopClip {
    pub fn glide(&self, a: &IDCompositionAnimation) -> Result<()> {
        // SAFETY: przycięcie i animacja z tego samego urządzenia
        unsafe { self.0.SetTop(a) }
    }
}

pub struct RightClip(IDCompositionRectangleClip);

impl RightClip {
    pub fn glide(&self, a: &IDCompositionAnimation) -> Result<()> {
        // SAFETY: przycięcie i animacja z tego samego urządzenia
        unsafe { self.0.SetRight(a) }
    }

    pub fn set(&self, x: f32) -> Result<()> {
        // SAFETY: jak wyżej
        unsafe { self.0.SetRight2(x) }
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

    pub fn update(&self, px: &[u32], w: i32, h: i32) -> Result<()> {
        assert_eq!(px.len(), (w * h) as usize);
        match self.hwnd {
            Some(hwnd) => upload(hwnd, px, w, h),
            None => Ok(()),
        }
    }

    pub fn hwnd(&self) -> Option<HWND> {
        self.hwnd
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // SAFETY: wizual i rodzic z urządzenia tego wątku
        let _ = unsafe { self.parent.RemoveVisual(&self.visual) };
        if let Some(hwnd) = self.hwnd {
            // SAFETY: okno utworzone w `layer` na tym wątku
            let _ = unsafe { DestroyWindow(hwnd) };
        }
    }
}

fn inked(px: &[u32], w: i32) -> (i32, i32) {
    let (mut cols, mut rows) = (1, 1);
    for (y, line) in px.chunks_exact(w.max(1) as usize).enumerate() {
        if let Some(x) = line.iter().rposition(|p| *p != 0) {
            (cols, rows) = (cols.max(x as i32 + 1), y as i32 + 1);
        }
    }
    (cols, rows)
}

fn upload(hwnd: HWND, px: &[u32], w: i32, h: i32) -> Result<()> {
    assert_eq!(px.len(), (w * h) as usize);
    let (cx, cy) = inked(px, w);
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
    // SAFETY: bufor DIB ma w·h pikseli 32-bitowych i żyje do DeleteObject
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let old = SelectObject(dc, bmp.into());
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), px.len()).copy_from_slice(px);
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
            Some(&SIZE { cx, cy }),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_is_as_big_as_its_ink() {
        let px = [0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(inked(&px, 4), (2, 1));
        assert_eq!(inked(&[0; 12], 4), (1, 1));
        assert_eq!(inked(&[7; 12], 4), (4, 3));
    }
}
