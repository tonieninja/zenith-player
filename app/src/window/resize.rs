// płynne rozciąganie okna, okładki i tła dochodzą, gdy krawędź stanie

use std::cell::RefCell;
use std::time::Duration;

const STILL: Duration = Duration::from_millis(120);

type Key = (&'static str, usize);
type Job = (Key, Box<dyn FnOnce()>);

thread_local! {
    static STOP: slint::Timer = slint::Timer::default();
    static LATER: RefCell<Vec<Job>> = const { RefCell::new(Vec::new()) };
}

pub fn moved() {
    STOP.with(|t| t.start(slint::TimerMode::SingleShot, STILL, still));
}

fn still() {
    LATER.take().into_iter().for_each(|(_, f)| f());
}

pub fn going() -> bool {
    STOP.with(slint::Timer::running)
}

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
