// Półka przewijana w bok: jedno machnięcie to jedna strona, a po chwili ciszy można machnąć znowu.
#![allow(deprecated)] // ui/*.slint nie mają jeszcze edycji 1.19
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};
use std::rc::Rc;
use std::time::Duration;

slint::slint! {
    import { Swipe, Shelf } from "../ui/feed.slint";
    export component Page inherits Window {
        in-out property <int> at;
        in property <Shelf> shelf: { can-prev: true, can-next: true };
        width: 300px;
        height: 200px;
        Swipe {
            shelf: root.shelf;
            turn(d) => { root.at += d; }
        }
    }
}

struct One;
impl Platform for One {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

#[test]
fn one_flick_turns_one_page() {
    slint::platform::set_platform(Box::new(One)).unwrap();
    let page = Page::new().unwrap();
    page.show().unwrap();
    page.window().set_size(slint::PhysicalSize::new(300, 200));
    let position = LogicalPosition::new(150.0, 100.0);
    let flick = |delta_x: f32, delta_y: f32, times: usize| {
        for _ in 0..times {
            page.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x, delta_y });
            slint::platform::update_timers_and_animations();
        }
    };
    let quiet = || {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(10));
            slint::platform::update_timers_and_animations();
        }
    };
    page.window().dispatch_event(WindowEvent::PointerMoved { position });
    flick(-15.0, 2.0, 20);
    assert_eq!(page.get_at(), 1, "bezwład gładzika nie przewija dalej");
    quiet();
    flick(60.0, 0.0, 1);
    assert_eq!(page.get_at(), 0, "po ciszy półka wraca");
    quiet();
    flick(-20.0, 0.0, 1);
    quiet();
    flick(-20.0, 0.0, 1);
    assert_eq!(page.get_at(), 0, "dwa drobne ruchy to nie machnięcie");
    quiet();
    flick(3.0, -60.0, 3);
    assert_eq!(page.get_at(), 0, "ruch w pionie należy do strony");
}
