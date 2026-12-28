// teksty są w binarce, bo wersja portable nie ma plików obok, a okno dostaje linie wokół widoku.
use crate::mono::Mono;
use crate::ui::{AppWindow, Lic};
use slint::ComponentHandle;
use std::cell::RefCell;

static TEXTS: [&str; 4] = [
    include_str!("../../NOTICE"),
    include_str!("../../THIRD_PARTY_NOTICES.md"),
    include_str!("../../LICENSE"),
    include_str!("../../src-tauri/src/romanize/LICENSE"),
];
// biblioteki Rusta spisane przez scripts/dependencies.mjs, patrz build.rs
static LIBRARIES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/licenses.z"));

thread_local! {
    // linie i rozpakowane LIBRARIES, tylko póki okno jest otwarte
    static SHOWN: RefCell<(Mono, String)> = RefCell::default();
}

fn view(w: &AppWindow, top: i32, cols: i32) {
    let top = top.max(0) as usize;
    let shown = SHOWN.with(|s| {
        let (m, libraries) = &mut *s.borrow_mut();
        let resized = m.resized(cols.max(20) as usize);
        if resized {
            if libraries.is_empty() {
                *libraries = zenith_player_lib::unpack(LIBRARIES);
            }
            // pusta linia zamiast odstępu 16 px między tekstami
            m.set(TEXTS.into_iter().chain([libraries.as_str()]).flat_map(|t| [t, ""]));
        }
        (resized || m.left(top)).then(|| {
            let text = |i: usize| TEXTS.get(i / 2).copied().unwrap_or(libraries.as_str());
            let lines = m.lines(top, |i| (if i % 2 == 0 { text(i) } else { "" }, 2));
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
            // tekst i spis linii nie muszą czekać w pamięci do następnego otwarcia
            SHOWN.with(|s| *s.borrow_mut() = Default::default());
        }
    });
}
