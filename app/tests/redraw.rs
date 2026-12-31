use slint::platform::software_renderer::{
    LineBufferProvider, MinimalSoftwareWindow, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, Model, ModelRc, Rgb8Pixel, VecModel};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

const W: usize = 480;
const H: usize = 360;

slint::slint! {
    #[edition = "1.19"]
    export struct Line { tint: color, on: bool, dim: float }

    component Card inherits Rectangle {
        in property <Line> line;
        width: 90px;
        height: 70px;
        opacity: line.dim;
        Rectangle {
            x: 4.5px;
            y: 3px;
            width: 80px;
            height: 50px;
            border-radius: 9px;
            background: line.tint;
            drop-shadow-blur: 5px;
            drop-shadow-offset-y: 2px;
            drop-shadow-color: #000000a0;
        }
        if line.on: Rectangle {
            y: 56px;
            height: 8px;
            background: #ffffff80;
        }
    }

    component Shelf inherits Rectangle {
        in property <[Line]> lines;
        in property <length> side;
        height: 83px;
        Flickable {
            y: 6px;
            height: 72px;
            content-width: 95px * lines.length;
            content-x: side;
            for l[i] in lines: Card { x: i * 95px; line: l; }
        }
    }

    export component Page inherits Window {
        in property <[Line]> lines;
        in property <length> at;
        in property <length> side;
        in property <length> gap;
        in property <bool> note;
        in property <bool> tall;
        width: 480px;
        height: 360px;
        background: @linear-gradient(120deg, #203040, #605030);
        Flickable {
            x: 10px;
            y: 20px;
            width: 460px;
            height: tall ? 330px : 300px;
            content-height: 3000px;
            content-y: at;
            for s in 3: Shelf { y: s * 90px + gap; lines: root.lines; side: root.side; }
            for l[i] in root.lines: Rectangle {
                y: 280px + gap + i * 41px;
                height: 37px;
                Card { x: 200px; line: l; }
                if l.on: Rectangle { x: 6px; width: 60px; height: 20px; clip: true; border-radius: 6px;
                    Rectangle { x: 20px; background: l.tint; }
                }
            }
        }
        if note: Rectangle { x: 100px; y: 200px; width: 260px; height: 50px; background: #10203080; border-radius: 12px; }
    }

    export component Still inherits Window {
        in property <Line> line;
        width: 480px;
        height: 360px;
        Rectangle {
            background: root.line.on ? root.line.tint : transparent;
            animate background { duration: 150ms; }
        }
        Rectangle {
            opacity: root.line.dim;
            animate opacity { duration: 0ms; }
            Rectangle { background: green; }
        }
        in property <bool> knob;
        if root.knob: Rectangle {
            background: ta.pressed ? red : blue;
            animate background { duration: 150ms; }
            Rectangle {
                width: ta.has-hover ? 23px : 20px;
                animate width { duration: 200ms; easing: spring(0.2); }
                background: green;
            }
            ta := TouchArea { }
        }
    }
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(Vec::new()) };
    static CLOCK: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

struct Two;
impl Platform for Two {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        WINDOWS.with_borrow_mut(|all| {
            let full = !all.is_empty();
            let buffer =
                if full { RepaintBufferType::NewBuffer } else { RepaintBufferType::ReusedBuffer };
            all.push(MinimalSoftwareWindow::new(buffer));
            Ok(all[all.len() - 1].clone() as Rc<dyn WindowAdapter>)
        })
    }
    fn duration_since_start(&self) -> Duration {
        CLOCK.get()
    }
}

fn pass(ms: u64) {
    CLOCK.set(CLOCK.get() + Duration::from_millis(ms));
    slint::platform::update_timers_and_animations();
}

struct Screen<'a>(&'a mut [Rgb8Pixel]);
impl LineBufferProvider for Screen<'_> {
    type TargetPixel = Rgb8Pixel;
    fn process_line(&mut self, y: usize, x: Range<usize>, draw: impl FnOnce(&mut [Rgb8Pixel])) {
        draw(&mut self.0[y * W..][x]);
    }
}

#[test]
fn same_value_no_animation() {
    slint::platform::set_platform(Box::new(Two)).unwrap();
    let page = Still::new().unwrap();
    page.show().unwrap();
    let window = WINDOWS.with_borrow(|all| all[0].clone());
    window.set_size(slint::PhysicalSize::new(W as u32, H as u32));
    let mut screen = vec![Rgb8Pixel::default(); W * H];
    let mut moves = |on, dim| {
        page.set_line(Line { tint: slint::Color::from_rgb_u8(200, 40, 40), on, dim });
        window.draw_if_needed(|r| {
            r.render_by_line(Screen(&mut screen));
        });
        window.has_active_animations()
    };
    moves(false, 0.0);
    assert!(!moves(false, 1.0));
    assert!(moves(true, 1.0));
}

#[test]
fn press_and_release() {
    slint::platform::set_platform(Box::new(Two)).unwrap();
    let page = Still::new().unwrap();
    page.set_knob(true);
    page.show().unwrap();
    let window = WINDOWS.with_borrow(|all| all[0].clone());
    window.set_size(slint::PhysicalSize::new(W as u32, H as u32));
    let mut screen = vec![Rgb8Pixel::default(); W * H];
    let mut moves_after = |ms| {
        pass(ms);
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render_by_line(Screen(&mut screen));
        });
        window.has_active_animations()
    };
    let (position, button) = (slint::LogicalPosition::new(50.0, 50.0), slint::platform::PointerEventButton::Left);
    moves_after(0);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    assert!(moves_after(10));
    assert!(!moves_after(60));
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(moves_after(10));
    assert!(moves_after(60));
    window.dispatch_event(WindowEvent::PointerExited);
    assert!(moves_after(10));
    window.dispatch_event(WindowEvent::PointerMoved { position });
    assert!(moves_after(10));
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    assert!(moves_after(10));
    assert!(!moves_after(60));
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(moves_after(10));
    i_slint_core::animations::settle();
    assert!(!moves_after(1));
    window.dispatch_event(WindowEvent::PointerExited);
    assert!(moves_after(10));
}

#[test]
fn finished_animation_stops() {
    slint::platform::set_platform(Box::new(Two)).unwrap();
    let page = Still::new().unwrap();
    page.show().unwrap();
    let window = WINDOWS.with_borrow(|all| all[0].clone());
    window.set_size(slint::PhysicalSize::new(W as u32, H as u32));
    let mut screen = vec![Rgb8Pixel::default(); W * H];
    let mut drawn = || {
        pass(3);
        window.request_redraw();
        let mut size = Default::default();
        window.draw_if_needed(|r| size = r.render_by_line(Screen(&mut screen)).bounding_box_size());
        size.width * size.height
    };
    drawn();
    page.set_line(Line { dim: 1.0, ..Default::default() });
    assert_eq!(drawn(), (W * H) as u32);
    assert_eq!(drawn(), 0);
}

fn differences(a: &[Rgb8Pixel], b: &[Rgb8Pixel]) -> usize {
    let far = |a: u8, b: u8| a.abs_diff(b) > 12;
    a.iter().zip(b).filter(|(a, b)| far(a.r, b.r) || far(a.g, b.g) || far(a.b, b.b)).count()
}

#[test]
fn partial_matches_full() {
    std::thread::scope(|s| {
        for (seed, scale) in [(1, 1.), (2, 1.), (3, 1.), (4, 1.), (10, 2.)] {
            s.spawn(move || random_steps(seed, scale));
        }
    });
}

fn random_steps(mut seed: u32, scale: f32) {
    slint::platform::set_platform(Box::new(Two)).unwrap();
    let mut roll = move |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let tints = [0xffc04040u32, 0xff40a060, 0xff4060c0, 0xffd0a020].map(slint::Color::from_argb_encoded);
    let lines: Vec<Line> = (0..24)
        .map(|i| Line { tint: tints[i % 4], on: i % 3 == 0, dim: if i % 5 == 0 { 0.5 } else { 1. } })
        .collect();
    let pages = [Page::new().unwrap(), Page::new().unwrap()];
    let models = [(); 2].map(|_| Rc::new(VecModel::from(lines.clone())));
    for (page, model) in pages.iter().zip(&models) {
        page.set_lines(ModelRc::from(model.clone()));
        page.show().unwrap();
        let scale = WindowEvent::ScaleFactorChanged { scale_factor: scale };
        page.window().dispatch_event(scale);
        page.window().set_size(slint::PhysicalSize::new(W as u32, H as u32));
    }
    let mut screens = [(); 2].map(|_| vec![Rgb8Pixel::default(); W * H]);
    let (mut at, mut side) = (0i32, 0i32);
    for step in 0..375 {
        for _ in 0..=roll(3) {
            let (what, line) = (roll(16), roll(models[0].row_count() as u32) as usize);
            let (tint, by) = (tints[roll(4) as usize], roll(121) as i32 - 60);
            match what {
                0..=6 => at = (at + by).clamp(-1200, 0),
                7 | 8 => side = (side + by).clamp(-900, 0),
                _ => {}
            }
            for (page, model) in pages.iter().zip(&models) {
                match what {
                    0..=6 => page.set_at(at as f32),
                    7 | 8 => page.set_side(side as f32),
                    9 | 10 => {
                        let old = model.row_data(line).unwrap();
                        model.set_row_data(line, Line { tint, on: by > 0, ..old });
                    }
                    11 if model.row_count() < 40 => model.insert(line, Line { tint, on: by > 0, dim: 1. }),
                    12 if model.row_count() > 8 => drop(model.remove(line)),
                    13 => page.set_note(by > 0),
                    14 => page.set_gap(if by > 0 { 7. } else { 0. }),
                    15 => page.set_tall(by > 0),
                    _ => {}
                }
            }
        }
        slint::platform::update_timers_and_animations();
        let windows = WINDOWS.with_borrow(|w| w.clone());
        for (window, screen) in windows.iter().zip(&mut screens) {
            window.draw_if_needed(|r| {
                r.render_by_line(Screen(screen));
            });
        }
        let n = differences(&screens[0], &screens[1]);
        assert_eq!(n, 0, "krok {step}: tyle innych pikseli");
    }
}

#[test]
fn icon_cached() {
    let icon = |side: u32| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"><circle r="9"/></svg>"#
        );
        let image = slint::Image::load_from_svg_data(svg.as_bytes()).unwrap();
        let [a, b] = [(); 2].map(|()| image.to_rgba8_premultiplied().unwrap());
        assert_eq!(a.as_bytes(), b.as_bytes());
        a.as_bytes().as_ptr() == b.as_bytes().as_ptr()
    };
    assert!(icon(24));
    assert!(!icon(65));
}

#[test]
fn icon_redrawn_per_size() {
    use i_slint_core::graphics::{ImageInner, SharedImageBuffer};
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle r="9"/></svg>"#;
    let image = slint::Image::load_from_svg_data(svg).unwrap();
    let at = |side: u32| match <&ImageInner>::from(&image).render_to_buffer(Some([side, side].into())) {
        Some(SharedImageBuffer::RGBA8Premultiplied(px)) => px.as_bytes().as_ptr() as usize,
        _ => panic!("brak obrazka"),
    };
    let grown: Vec<_> = (19..24).map(at).collect();
    assert_eq!(grown, (19..24).map(at).collect::<Vec<_>>());
}

#[test]
fn small_dirty_regions() {
    use i_slint_core::lengths::{LogicalPoint, LogicalRect, LogicalSize};
    let mut region = i_slint_core::partial_renderer::DirtyRegion::default();
    for (x, y) in [(0., 0.), (470., 0.), (0., 350.), (470., 350.), (240., 180.), (243., 180.)] {
        region.add_rect(LogicalRect::new(LogicalPoint::new(x, y), LogicalSize::new(10., 10.)));
    }
    assert_eq!(region.iter().map(|b| b.area()).sum::<f32>(), 4. * 100. + 130.);
}
