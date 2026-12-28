// Warstwy DirectComposition bez urządzenia D3D: piksele trzyma DWM (okno warstwowe), animacje liczy kompozytor.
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
    CreateWindowExW, DestroyWindow, GetLayeredWindowAttributes, GetWindow, IsWindowVisible, SetLayeredWindowAttributes,
    SetWindowPos, ShowWindow, UpdateLayeredWindow, GW_OWNER, LWA_ALPHA, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE,
    SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSENDCHANGING, SWP_NOZORDER, SW_SHOWNA, ULW_ALPHA, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Tyle okien zostaje na następne warstwy: jedna szyna tekstu ma ich około dwudziestu.
const POOL: usize = 24;
/// Szuflada kolejki robi naraz cztery kopie okna, żadne przejście więcej.
const SHOTS: usize = 4;
/// Sam rozmiar okna z zapasu: bez przesuwania, odmalowania i kopiowania starych pikseli.
const RESIZE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(
    SWP_NOMOVE.0 | SWP_NOZORDER.0 | SWP_NOACTIVATE.0 | SWP_NOREDRAW.0 | SWP_NOCOPYBITS.0 | SWP_NOSENDCHANGING.0,
);

pub struct Compositor {
    window: HWND,
    dev: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    /// zasłony przejść (veil.rs) pod treścią `root`, a nad rysunkiem okna
    under: IDCompositionVisual2,
    /// nakładki (menu, okna modalne) zawsze nad treścią `root`, np. nad szyną tekstu
    top: IDCompositionVisual2,
    /// puste okna na następne warstwy
    spare: std::cell::RefCell<Vec<HWND>>,
    /// i na kopie z `shot`: nowe na całą stronę trwa 2 ms w pierwszych klatkach przejścia, a zmiana rozmiaru 0,9
    shots: std::cell::RefCell<Vec<HWND>>,
}

thread_local! {
    static SHARED: std::cell::RefCell<Option<std::rc::Rc<Compositor>>> = const { std::cell::RefCell::new(None) };
    // same zasłony przejść to jeszcze nie treść nad oknem: bez tego każdy dymek szedłby drogą kopii pikseli
    static CONTENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // okno dialogowe bywa otwarte, zanim powstanie pierwsza warstwa (pytanie przy starcie, a tekst wczytany później)
    static BEHIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Otwarte okno dialogowe zasłania treść kompozytora, także tę, która dopiero powstanie.
pub fn set_behind(on: bool) {
    BEHIND.set(on);
}

/// Bez animacji (skórka pixel, „Ogranicz ruch”): `motion` od razu stoi na końcu; `curve` wypełnia tekst dalej.
pub fn set_still(on: bool) {
    STILL.set(on);
}

/// Jeden kompozytor na okno: system pozwala tylko na jeden cel topmost dla okna.
pub fn shared(window: HWND) -> Result<std::rc::Rc<Compositor>> {
    let first = !CONTENT.replace(true);
    let c = for_veil(window)?;
    if first && BEHIND.get() {
        c.content_opacity(0.0)?;
    }
    Ok(c)
}

/// Jak `shared`, ale dla przejść, po których nad oknem nic nie zostaje.
pub fn for_veil(window: HWND) -> Result<std::rc::Rc<Compositor>> {
    if let Some(c) = SHARED.with(|s| s.borrow().clone()) {
        return Ok(c);
    }
    let c = std::rc::Rc::new(Compositor::new(window)?);
    SHARED.with(|s| *s.borrow_mut() = Some(c.clone()));
    Ok(c)
}

/// Kompozytor i okna na kopie strony, po jednym na obieg pętli.
/// Bez zapasu pierwsze przejście zakładało je w swoich klatkach przez 4 ms.
pub fn prepare(window: HWND) {
    let add = move || {
        let Ok(c) = for_veil(window) else { return };
        let added = if c.shots.borrow().len() < SHOTS {
            c.blank().map(|hwnd| c.shots.borrow_mut().push(hwnd)).is_ok()
        } else {
            // zwykłe okno bierze czerń pod szufladą kolejki
            c.stock(window, 1).unwrap_or(false)
        };
        if added {
            prepare(window);
        }
    };
    let wait = std::time::Duration::from_millis(30);
    slint::Timer::single_shot(wait, move || crate::lyricsview::between_frames(add));
}

/// Kompozytor, jeśli już powstał; commit bez niego nie ma czego wysłać.
pub fn existing() -> Option<std::rc::Rc<Compositor>> {
    SHARED.with(|s| s.borrow().clone()).filter(|_| CONTENT.get())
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
            window,
            dev,
            _target: target,
            root,
            under,
            top,
            spare: Default::default(),
            shots: Default::default(),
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
        self.group_in(&self.top)
    }

    /// Grupa nad resztą treści: tekst piosenki leży nad słupkami widma niezależnie od tego, co powstało pierwsze.
    pub fn front(&self) -> Result<Node> {
        self.group_in(&self.root)
    }

    /// Grupa zasłony przejścia: pod tekstem i teledyskiem, nad rysunkiem okna.
    pub fn veil(&self) -> Result<Node> {
        self.group_in(&self.under)
    }

    /// Węzeł z `veil` albo `overlay` wraca nad całe swoje rodzeństwo.
    pub fn raise(&self, node: &Node) -> Result<()> {
        // SAFETY: jak w `group_in`; oba wejścia w życie razem, przy następnym commit
        unsafe {
            node.parent.RemoveVisual(&node.visual)?;
            node.parent.AddVisual(&node.visual, false, None)
        }
    }

    /// Zasłona pod wszystkimi, które już trwają.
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
        // SAFETY: wizual z tego urządzenia, `parent` żyje razem z kompozytorem; insertAbove = false bez
        // referencji kładzie go nad całym rodzeństwem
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
            // domyślny tryb zostawia na łukach schodki
            node.visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            node.visual.SetClip(&clip)
        }
    }

    /// Przycięcie z ruchomą górą i rogami `r`: słupek zmienia wysokość jedną liczbą, bez rysowania.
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

    /// Przycięcie z ruchomą prawą krawędzią, na początku zamknięte: odsłania linię w miarę śpiewania.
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

    /// Warstwa z pikselami premultiplied BGRA, wiersze od góry.
    pub fn layer(
        &self,
        owner: HWND,
        parent: Option<&Node>,
        px: &[u32],
        w: i32,
        h: i32,
    ) -> Result<Node> {
        let spare = self.spare.borrow_mut().pop();
        let hwnd = spare.map_or_else(|| cloaked(owner, w, h), Ok)?;
        self.fill(hwnd, parent, |hwnd| upload(hwnd, px, w, h))
    }

    /// Jedno puste okno na zapas, póki jest ich mniej niż `n`: samo okno trwa dłużej niż jego piksele, a wiersz ma ich
    /// kilkanaście. Rozkłada to na osobne obiegi pętli; false, gdy zapas jest pełny.
    pub fn stock(&self, owner: HWND, n: usize) -> Result<bool> {
        if self.spare.borrow().len() >= n {
            return Ok(false);
        }
        let hwnd = cloaked(owner, 1, 1)?;
        self.spare.borrow_mut().push(hwnd);
        // SAFETY: okno powstało wyżej
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        Ok(true)
    }

    /// Puste okno na kopię z `shot`.
    fn blank(&self) -> Result<HWND> {
        let hwnd = cloaked(self.window, 1, 1)?;
        // SAFETY: okno powstało wyżej
        unsafe {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }
        Ok(hwnd)
    }

    /// Okna na `n` następnych `shot` dostają rozmiar zawczasu: między klatkami zajmowało to 1 ms z 5 na każde.
    pub fn grow(&self, [x0, y0, x1, y1]: [usize; 4], n: usize) -> Result<()> {
        while self.shots.borrow().len() < n {
            let hwnd = self.blank()?;
            self.shots.borrow_mut().push(hwnd);
        }
        // SAFETY: okna tego wątku, z zapasu albo założone wyżej; `shot` bierze je od końca
        self.shots.borrow().iter().rev().take(n).try_for_each(|hwnd| unsafe {
            SetWindowPos(*hwnd, None, 0, 0, (x1 - x0) as i32, (y1 - y0) as i32, RESIZE)
        })
    }

    /// Warstwa z tym, co okno `owner` ma teraz na powierzchni w prostokącie [x0, y0, x1, y1]; bez kopii w procesie.
    pub fn shot(&self, owner: HWND, parent: &Node, [x0, y0, x1, y1]: [usize; 4]) -> Result<Node> {
        let (w, h) = ((x1 - x0) as i32, (y1 - y0) as i32);
        i_slint_backend_winit::finish_frame();
        // prosto z okna do okna: przez własną bitmapę i UpdateLayeredWindow ta sama kopia trwała 8 ms zamiast 1
        let spare = self.shots.borrow_mut().pop();
        self.fill(spare.map_or_else(|| self.blank(), Ok)?, Some(parent), |hwnd| {
            // SAFETY: oba okna żyją, a ich DC wracają do systemu przed wyjściem
            unsafe {
                SetWindowPos(hwnd, None, 0, 0, w, h, RESIZE)?;
                let (from, to) = (GetDC(Some(owner)), GetDC(Some(hwnd)));
                let copied = BitBlt(to, 0, 0, w, h, Some(from), x0 as i32, y0 as i32, SRCCOPY);
                ReleaseDC(Some(hwnd), to);
                ReleaseDC(Some(owner), from);
                // WM_PAINT zamalowałby kopię tłem kontrolki
                let _ = ValidateRect(Some(hwnd), None);
                let _ = GdiFlush();
                copied
            }
        })
    }

    fn fill(&self, hwnd: HWND, parent: Option<&Node>, fill: impl FnOnce(HWND) -> Result<()>) -> Result<Node> {
        // SAFETY: okno pomocnicze należy do tego wątku i żyje do Drop węzła
        unsafe {
            if let Err(e) = fill(hwnd) {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
            // okno z zapasu już stoi, a ponowne pokazanie trwa 0,5 ms
            if !IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
            }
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
            // do tej chwili DWM składa ekran w każdej klatce, choć wartość już stoi
            a.End(end + 0.05, steps.last().map_or(0.0, |s| s.to))?;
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

    /// Okno warstwy; puste przy węźle, który tylko powtarza cudzy obraz.
    pub fn hwnd(&self) -> Option<HWND> {
        self.hwnd
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // SAFETY: wizual i rodzic z urządzenia tego wątku; zmiana wchodzi przy następnym commit
        let _ = unsafe { self.parent.RemoveVisual(&self.visual) };
        self.hwnd.into_iter().for_each(bury);
    }
}

thread_local!(static DEAD: std::cell::RefCell<Vec<HWND>> = const { std::cell::RefCell::new(Vec::new()) });

/// Niewidoczne już okna schodzą po jednym na obieg pętli: wiersz tekstu ma ich kilka, a szyna ze dwadzieścia.
fn bury(hwnd: HWND) {
    let dead = DEAD.try_with(|d| {
        d.borrow_mut().push(hwnd);
        d.borrow().len()
    });
    if dead == Ok(1) {
        close_next();
    }
}

fn close_next() {
    crate::lyricsview::between_frames(|| {
        if let Some(hwnd) = DEAD.with(|d| d.borrow_mut().pop()).filter(|h| !reuse(*h)) {
            // SAFETY: okno utworzone w `layer` albo `shot` na tym wątku
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        if DEAD.with(|d| !d.borrow().is_empty()) {
            close_next();
        }
    });
}

/// Okno po warstwie zostaje puste na następną, bo założenie i zamknięcie nowego trwa ponad 2 ms, a to 0,2.
fn reuse(hwnd: HWND) -> bool {
    let Some(c) = SHARED.with(|s| s.borrow().clone()) else { return false };
    // SAFETY: okno tego wątku; atrybuty zwraca tylko okno z `shot`, bo reszta dostaje piksele z UpdateLayeredWindow
    unsafe {
        if GetWindow(hwnd, GW_OWNER).ok() != Some(c.window) {
            return false;
        }
        let shot = GetLayeredWindowAttributes(hwnd, None, None, None).is_ok();
        let (mut to, most) = if shot { (c.shots.borrow_mut(), SHOTS) } else { (c.spare.borrow_mut(), POOL) };
        // puste zajmuje jeden piksel zamiast całej strony
        let kept = to.len() < most
            && if shot { SetWindowPos(hwnd, None, 0, 0, 1, 1, RESIZE) } else { upload(hwnd, &[0], 1, 1) }.is_ok();
        if kept {
            to.push(hwnd);
        }
        kept
    }
}

/// Rozmiar bez przezroczystego marginesu z prawej i z dołu: krótki wiersz tekstu zajmowałby w DWM całą kolumnę.
fn inked(px: &[u32], w: i32) -> (i32, i32) {
    let (mut cols, mut rows) = (1, 1);
    for (y, line) in px.chunks_exact(w.max(1) as usize).enumerate() {
        if let Some(x) = line.iter().rposition(|p| *p != 0) {
            (cols, rows) = (cols.max(x as i32 + 1), y as i32 + 1);
        }
    }
    (cols, rows)
}

/// Okno warstwowe ukryte przed użytkownikiem, którego powierzchnię DWM i tak trzyma.
fn cloaked(owner: HWND, w: i32, h: i32) -> Result<HWND> {
    // SAFETY: `owner` to żywe okno tego wątku, a nowe należy do wywołującego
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
        Ok(hwnd)
    }
}

fn upload(hwnd: HWND, px: &[u32], w: i32, h: i32) -> Result<()> {
    assert_eq!(px.len(), (w * h) as usize);
    let (cx, cy) = inked(px, w);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: cx,
            biHeight: -cy,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: bufor DIB ma cx·cy pikseli 32-bitowych i żyje do DeleteObject; DC i bitmapa zwalniane przed wyjściem
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let old = SelectObject(dc, bmp.into());
        let (cols, all) = (cx as usize, (cx * cy) as usize);
        let to = std::slice::from_raw_parts_mut(bits.cast::<u32>(), all).chunks_exact_mut(cols);
        to.zip(px.chunks(w.max(1) as usize)).for_each(|(to, line)| to.copy_from_slice(&line[..cols]));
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
