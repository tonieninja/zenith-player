// teksty są w binarce, bo wersja portable nie ma plików obok, a okno dostaje linie wokół widoku.
use crate::mono::Mono;
use crate::ui::{AppWindow, Lic};
use slint::ComponentHandle;
use std::cell::RefCell;

// `static`, bo stała wkleja się w każde użycie i ponad 1 MB tekstu leżał w programie dwa razy
static TEXTS: [&str; 5] = [
    include_str!("../../NOTICE"),
    include_str!("../../THIRD_PARTY_NOTICES.md"),
    include_str!("../../LICENSE"),
    include_str!("../../src-tauri/src/romanize/LICENSE"),
    // biblioteki Rusta spisane przez scripts/dependencies.mjs, patrz build.rs
    include_str!(concat!(env!("OUT_DIR"), "/licenses.txt")),
];

thread_local! {
    static MONO: RefCell<Mono> = RefCell::default();
}

fn view(w: &AppWindow, top: i32, cols: i32) {
    let top = top.max(0) as usize;
    let shown = MONO.with(|m| {
        let mut m = m.borrow_mut();
        let resized = m.resized(cols.max(20) as usize);
        if resized {
            // pusta linia zamiast odstępu 16 px między tekstami
            m.set(TEXTS.iter().flat_map(|t| [*t, ""]));
        }
        (resized || m.left(top)).then(|| {
            let lines = m.lines(top, |i| (if i % 2 == 0 { TEXTS[i / 2] } else { "" }, 2));
            (m.len(), m.first(), lines)
        })
    });
    if let Some((total, first, lines)) = shown {
        let lic = w.global::<Lic>();
        lic.set_total(total as i32);
        lic.set_first(first as i32);
        lic.set_lines(lines);
    }
}

pub fn show(w: &AppWindow) {
    w.global::<Lic>().set_open(true);
}

pub fn install(w: &AppWindow) {
    let lic = w.global::<Lic>();
    let weak = w.as_weak();
    lic.on_view(move |top, cols| {
        if let Some(w) = weak.upgrade() {
            view(&w, top, cols);
        }
    });
    let weak = w.as_weak();
    lic.on_close(move || {
        if let Some(w) = weak.upgrade() {
            let lic = w.global::<Lic>();
            lic.set_open(false);
            lic.set_lines(Default::default());
            // spis linii nie musi czekać w pamięci do następnego otwarcia
            MONO.with(|m| *m.borrow_mut() = Mono::default());
        }
    });
}
