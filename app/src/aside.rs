// Okna obok głównego: mini, nakładka, drugi ekran i małe okno przy zegarze.
use crate::mini::Place;
use i_slint_backend_winit::{zoom, WinitWindowAccessor};
use slint::ComponentHandle;
use std::future::Future;
use std::task::Poll;
use zenith_player_lib as zp;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub whole: Place,
    // bez paska zadań
    pub work: Place,
    pub scale: f64,
}

impl Screen {
    /// Rozmiar okna w pikselach tego ekranu.
    pub fn px(&self, size: (f32, f32)) -> (i32, i32) {
        let k = self.scale * zoom() as f64;
        ((size.0 as f64 * k).round() as i32, (size.1 as f64 * k).round() as i32)
    }
}

/// Ekrany, pierwszy ten z oknem głównym; nowe okno nie ma jeszcze skąd ich wziąć.
pub fn screens(main: &slint::Window) -> Vec<Screen> {
    main.with_winit_window(|ww| {
        let home = ww.current_monitor().or_else(|| ww.primary_monitor());
        let mut all: Vec<_> = ww.available_monitors().collect();
        all.sort_by_key(|m| Some(m) != home.as_ref());
        all.iter()
            .map(|m| {
                let (p, s) = (m.position(), m.size());
                let whole = Place { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 };
                Screen { whole, work: crate::mini::area_of(m), scale: m.scale_factor() }
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Wywołuje `f`, gdy winit utworzy okno, czyli w następnym obiegu pętli; istniejące też nie od razu.
pub fn ready<T: ComponentHandle + 'static>(w: &T, f: impl FnOnce(&T) + 'static) {
    let weak = w.as_weak();
    // tylko słaby uchwyt: okno zamknięte, zanim powstało, ma się już nie pokazać
    let made = std::future::poll_fn(move |cx| {
        let Some(w) = weak.upgrade() else { return Poll::Ready(None) };
        let ready = std::pin::pin!(w.window().winit_window()).poll(cx);
        ready.map(|r| r.is_ok().then_some(w))
    });
    let _ = slint::spawn_local(async move {
        if let Some(w) = made.await {
            f(&w);
        }
    });
}

/// Pokazuje okno od razu na swoim miejscu: powstaje ukryte, bo inaczej mignęłoby tam, gdzie wskaże system.
/// Bez `focus` klawiatura zostaje w oknie, w którym była.
pub fn show<T: ComponentHandle + 'static>(
    w: &T,
    size: (f32, f32),
    at: Option<(i32, i32)>,
    tune: impl FnOnce(&T) + 'static,
    focus: bool,
) {
    // bez powiększenia interfejsu: Slint dolicza je sam, gdy okno powstanie
    w.window().set_size(slint::LogicalSize::new(size.0, size.1));
    if let Some((x, y)) = at {
        w.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    let reveal = |w: &T| {
        if let Err(e) = w.show() {
            zp::diag::warn(format!("[app] side window: {e}"));
        }
    };
    // Wayland nie zna ukrytych okien
    if zp::native_wayland() {
        reveal(w);
    }
    let open = move |w: &T| {
        tune(w);
        #[cfg(windows)]
        // SAFETY: bez argumentów, czyta tylko stan tego wątku
        let before = unsafe { GetActiveWindow() };
        reveal(w);
        // dopiero po pokazaniu, wcześniej na pasku zadań nie ma czego usunąć; ok. 3 ms, więc nie razem z pierwszą klatką
        #[cfg(windows)]
        {
            let weak = w.as_weak();
            crate::lyricsview::between_frames(move || {
                use winit::platform::windows::WindowExtWindows;
                if let Some(w) = weak.upgrade() {
                    w.window().with_winit_window(|ww| ww.set_skip_taskbar(true));
                }
            });
        }
        if focus {
            w.window().with_winit_window(|ww| ww.focus_window());
        }
        // puste, gdy fokus ma inny program
        #[cfg(windows)]
        if !focus && !before.is_invalid() {
            // SAFETY: okno tego samego wątku, przed chwilą aktywne
            let _ = unsafe { SetActiveWindow(before) };
        }
    };
    ready(w, move |w| {
        // utworzenie okna i pokazanie go trwają po ok. 3 ms; jedno po drugim zabierały głównemu klatkę
        #[cfg(windows)]
        {
            let weak = w.as_weak();
            crate::lyricsview::between_frames(move || {
                if let Some(w) = weak.upgrade() {
                    open(&w);
                }
            });
        }
        #[cfg(not(windows))]
        open(w);
    });
}

#[cfg(test)]
mod tests {
    use slint::platform::software_renderer::{RepaintBufferType, SoftwareRenderer};
    use slint::platform::{Platform, Renderer, WindowAdapter};
    use std::cell::RefCell;
    use std::rc::{Rc, Weak};

    struct Fake {
        window: slint::Window,
        renderer: SoftwareRenderer,
        log: Rc<RefCell<Vec<String>>>,
    }

    impl WindowAdapter for Fake {
        fn window(&self) -> &slint::Window {
            &self.window
        }
        fn size(&self) -> slint::PhysicalSize {
            slint::PhysicalSize::new(10, 10)
        }
        fn renderer(&self) -> &dyn Renderer {
            &self.renderer
        }
        fn set_visible(&self, on: bool) -> Result<(), slint::PlatformError> {
            self.log.borrow_mut().push(format!("visible {on}"));
            Ok(())
        }
        fn set_position(&self, p: slint::WindowPosition) {
            let p = p.to_physical(1.0);
            self.log.borrow_mut().push(format!("at {},{}", p.x, p.y));
        }
        fn set_size(&self, s: slint::WindowSize) {
            let s = s.to_physical(1.0);
            self.log.borrow_mut().push(format!("size {}x{}", s.width, s.height));
        }
    }

    struct FakePlatform(Rc<RefCell<Vec<String>>>);

    impl Platform for FakePlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            let log = self.0.clone();
            Ok(Rc::new_cyclic(|w: &Weak<Fake>| Fake {
                window: slint::Window::new(w.clone()),
                renderer: SoftwareRenderer::new_with_repaint_buffer_type(RepaintBufferType::NewBuffer),
                log,
            }))
        }
    }

    // okno pokazane od razu w open() stanęłoby tam, gdzie wskaże system
    #[test]
    fn the_place_is_known_before_the_window_is_visible() {
        let log = Rc::new(RefCell::new(Vec::new()));
        slint::platform::set_platform(Box::new(FakePlatform(log.clone()))).unwrap();
        let m = crate::ui::MiniWindow::new().unwrap();
        log.borrow_mut().clear();
        super::show(&m, (418.0, 104.0), Some((60, 40)), |_| {}, false);
        assert_eq!(*log.borrow(), ["size 418x104", "at 60,40"]);
    }
}
