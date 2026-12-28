// Rozciąganie okna: rozmiar zmienia się przy każdym ruchu myszy, a okładki i tła liczą się w nim raz, gdy okno stanie.
use std::cell::RefCell;
use std::time::Duration;

/// Tyle bez nowego rozmiaru znaczy, że krawędź okna stoi.
const STILL: Duration = Duration::from_millis(120);

/// Czego dotyczy zadanie: strona i numer półki.
type Key = (&'static str, usize);
type Job = (Key, Box<dyn FnOnce()>);

thread_local! {
    static STOP: slint::Timer = slint::Timer::default();
    static LATER: RefCell<Vec<Job>> = const { RefCell::new(Vec::new()) };
}

/// Okno dostało nowy rozmiar.
pub fn moved() {
    STOP.with(|t| t.start(slint::TimerMode::SingleShot, STILL, still));
}

fn still() {
    LATER.take().into_iter().for_each(|(_, f)| f());
}

/// Czy użytkownik właśnie rozciąga okno.
pub fn going() -> bool {
    STOP.with(slint::Timer::running)
}

/// `f` od razu, a przy rozciąganiu raz, gdy okno stanie; nowsze zastępuje starsze o tym samym kluczu.
pub fn settle(key: Key, f: impl FnOnce() + 'static) {
    if !going() {
        return f();
    }
    LATER.with_borrow_mut(|l| {
        l.retain(|(k, _)| *k != key);
        l.push((key, Box::new(f)));
    });
}

#[test]
fn a_stretched_window_counts_once() {
    use std::{cell::Cell, rc::Rc};
    let ran = Rc::new(Cell::new(0));
    let job = |n: i32| {
        let ran = ran.clone();
        move || ran.set(ran.get() * 10 + n)
    };
    settle(("a", 0), job(1));
    assert_eq!(ran.get(), 1);
    moved();
    settle(("a", 0), job(2));
    settle(("a", 1), job(3));
    settle(("a", 0), job(4));
    assert_eq!(ran.get(), 1);
    still();
    assert_eq!(ran.get(), 134);
}
