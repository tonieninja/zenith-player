// Dotyk i pióro: przytrzymanie w miejscu otwiera menu jak prawy przycisk; stuknięcie i przewijanie robi już Slint.
use crate::ui::AppWindow;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};
use std::cell::RefCell;
use std::time::Duration;
use winit::event::TouchPhase;

/// Tyle co przytrzymanie w Windows.
const HOLD: Duration = Duration::from_millis(500);
/// Drżący palec w px logicznych; dalej to już przewijanie.
const SLACK: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// liczyć czas od teraz
    Arm,
    /// to nie jest przytrzymanie
    Drop,
    /// menu już stoi, a ruch tego samego palca przewijałby stronę pod nim
    Eat,
    Pass,
}

#[derive(Default)]
struct Finger {
    id: u64,
    from: Option<(f32, f32)>,
    open: bool,
}

impl Finger {
    fn step(&mut self, phase: TouchPhase, id: u64, (x, y): (f32, f32)) -> Step {
        match phase {
            // drugi palec to gest, a nie przytrzymanie
            TouchPhase::Started if self.from.is_some() || self.open => {
                self.from = None;
                Step::Drop
            }
            TouchPhase::Started => {
                *self = Finger { id, from: Some((x, y)), open: false };
                Step::Arm
            }
            _ if id != self.id => Step::Pass,
            TouchPhase::Moved if self.open => Step::Eat,
            TouchPhase::Moved => match self.from {
                Some((fx, fy)) if (x - fx).hypot(y - fy) > SLACK => {
                    self.from = None;
                    Step::Drop
                }
                _ => Step::Pass,
            },
            TouchPhase::Ended | TouchPhase::Cancelled => {
                *self = Finger::default();
                Step::Drop
            }
        }
    }
}

thread_local! {
    static FINGER: RefCell<Finger> = RefCell::default();
    static TIMER: slint::Timer = slint::Timer::default();
}

/// Zdarzenie palca albo pióra w px logicznych; true, gdy Slint ma go nie zobaczyć.
pub fn touch(w: &AppWindow, phase: TouchPhase, id: u64, at: (f32, f32)) -> bool {
    let step = FINGER.with_borrow_mut(|f| f.step(phase, id, at));
    match step {
        Step::Arm => {
            let weak = w.as_weak();
            TIMER.with(|t| t.start(slint::TimerMode::SingleShot, HOLD, move || {
                if let Some(w) = weak.upgrade() {
                    open(&w);
                }
            }));
        }
        Step::Drop => TIMER.with(slint::Timer::stop),
        Step::Eat | Step::Pass => {}
    }
    step == Step::Eat
}

fn open(w: &AppWindow) {
    let Some((x, y)) = FINGER.with_borrow_mut(|f| {
        f.open = f.from.is_some();
        f.from.take()
    }) else {
        return;
    };
    let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Right);
    // wyjście wskaźnika zdejmuje wciśnięcie, więc puszczenie palca niczego nie kliknie
    for ev in [
        WindowEvent::PointerExited,
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        let _ = w.window().dispatch_event_with_result(ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_still_finger_holds() {
        use TouchPhase::*;
        let mut f = Finger::default();
        assert_eq!(f.step(Started, 1, (50.0, 50.0)), Step::Arm);
        assert_eq!(f.step(Moved, 1, (54.0, 53.0)), Step::Pass);
        assert_eq!(f.step(Moved, 1, (50.0, 80.0)), Step::Drop, "przewijanie");
        assert_eq!(f.step(Ended, 1, (50.0, 90.0)), Step::Drop);
        assert_eq!(f.step(Started, 2, (0.0, 0.0)), Step::Arm);
        assert_eq!(f.step(Started, 3, (90.0, 0.0)), Step::Drop, "dwa palce to gest");
        f = Finger { id: 4, from: None, open: true };
        assert_eq!(f.step(Moved, 4, (300.0, 0.0)), Step::Eat, "menu już otwarte");
        assert_eq!(f.step(Ended, 4, (300.0, 0.0)), Step::Drop);
        assert!(!f.open);
    }
}
