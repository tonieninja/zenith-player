// Skróty globalne: każda akcja idzie przez to samo tray_action co menu zasobnika.
use crate::ui::SetRow;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::{Cell, RefCell};
use winit::event::WindowEvent;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use zenith_player_lib::{self as zp, prefs};

thread_local! {
    // menedżer musi żyć na wątku okna, bo jego ukryte okno odbiera WM_HOTKEY
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
    static ID: RefCell<String> = const { RefCell::new(String::new()) };
    // akcje, których skrótu nie dało się zarejestrować (zajęte przez inny program)
    static TAKEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static LISTEN: Cell<Option<usize>> = const { Cell::new(None) };
    static STOPPED: Cell<Option<usize>> = const { Cell::new(None) };
    static MODS: Cell<ModifiersState> = const { Cell::new(ModifiersState::empty()) };
    static ALT_GR: Cell<bool> = const { Cell::new(false) };
}

pub const STORE: &str = "zenith_global_hotkeys";

pub fn install(id: &str) {
    ID.with(|i| *i.borrow_mut() = id.to_string());
    TAKEN.with(|t| t.borrow_mut().clear());
    if !zp::hotkeys_enabled(id) {
        #[cfg(target_os = "linux")]
        if zp::native_wayland() {
            zp::portal_hotkeys(Vec::new());
        }
        return;
    }
    let mut bindings = zp::saved_hotkey_bindings();
    bindings.retain(|(a, _)| offered(a));
    // global-hotkey łapie klawisze tylko przez X11; na Waylandzie rejestracja „udaje się”, a skrót nigdy nie działa
    #[cfg(target_os = "linux")]
    if zp::native_wayland() {
        zp::portal_hotkeys(bindings);
        return;
    }
    let Ok(m) = GlobalHotKeyManager::new() else {
        return;
    };
    let mut live: Vec<(u32, String)> = Vec::new();
    let mut taken = Vec::new();
    for (action, acc) in bindings {
        let Some(hk) = zp::parse_accelerator(&acc) else {
            continue;
        };
        if live.iter().any(|(id, _)| *id == hk.id()) {
            continue;
        }
        match m.register(hk) {
            Ok(()) => live.push((hk.id(), action)),
            Err(e) => {
                zp::diag::debug(format!("[zenith] global shortcut {acc} unavailable: {e}"));
                taken.push(action);
            }
        }
    }
    TAKEN.with(|t| *t.borrow_mut() = taken);
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state != HotKeyState::Pressed {
            return;
        }
        if let Some((_, action)) = live.iter().find(|(id, _)| *id == e.id) {
            if action == crate::quick::ACTION {
                crate::quick::toggle_search();
            } else {
                zp::tray_action(action);
            }
        }
    }));
    MANAGER.with(|c| *c.borrow_mut() = Some(m));
}

/// Po zmianie skrótów albo włączeniu wtyczki: stary menedżer zwalnia swoje skróty przy zamknięciu.
pub fn reinstall() {
    GlobalHotKeyEvent::set_event_handler(None::<fn(GlobalHotKeyEvent)>);
    MANAGER.with(|c| c.borrow_mut().take());
    let id = ID.with(|i| i.borrow().clone());
    install(&id);
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Wayland nie pozwala postawić okna szukania na środku ekranu ani dać mu fokusu.
fn offered(action: &str) -> bool {
    action != crate::quick::ACTION || !zp::native_wayland()
}

fn name(action: &str) -> String {
    tr(&format!("hkAction_{}", action.replace('-', "_")))
}

fn save(bindings: &[(String, String)]) {
    let map: serde_json::Map<String, serde_json::Value> = bindings
        .iter()
        .map(|(a, acc)| (a.clone(), acc.as_str().into()))
        .collect();
    prefs::put(STORE, &serde_json::Value::Object(map).to_string());
    reinstall();
}

/// Pole na akcję z „Wyczyść”, zajęte skróty i przywrócenie domyślnych.
pub fn rows() -> Vec<SetRow> {
    let row = |id: &str| SetRow {
        id: format!("global-hotkeys:{id}").into(),
        sub: 1,
        ..SetRow::default()
    };
    let mut rows = crate::linux_notes::rows("global-hotkeys");
    if cfg!(target_os = "linux") {
        rows.push(SetRow {
            desc: tr("hkLinuxMpris").into(),
            ..row("mpris")
        });
    }
    rows.push(SetRow {
        desc: tr("hkHint").into(),
        ..row("hint")
    });
    let listening = LISTEN.get();
    for (i, (action, acc)) in zp::saved_hotkey_bindings().into_iter().enumerate().filter(|(_, b)| offered(&b.0)) {
        let shown = if listening == Some(i) {
            tr("hkPress")
        } else if acc.is_empty() {
            tr("hkNone")
        } else {
            crate::keys::pretty(&acc.replace("Key", "").replace("Digit", ""))
        };
        rows.push(SetRow {
            kind: 3,
            name: name(&action).into(),
            button: shown.into(),
            button_2: if acc.is_empty() { String::new() } else { tr("hkClear") }.into(),
            primary: listening == Some(i),
            ..row(&format!("act={action}"))
        });
    }
    let taken = TAKEN.with(|t| t.borrow().clone());
    if !taken.is_empty() {
        let list = taken.iter().map(|a| name(a)).collect::<Vec<_>>().join(", ");
        rows.push(SetRow {
            desc: tr("hkTaken").replace("{list}", &list).into(),
            ..row("taken")
        });
    }
    rows.push(SetRow {
        kind: 3,
        button: tr("hkReset").into(),
        ..row("reset")
    });
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

/// Przycisk panelu: 1 zaczyna łapanie skrótu, 2 czyści pole.
pub fn settings_press(w: &crate::ui::AppWindow, id: &str, which: i32) -> bool {
    use slint::ComponentHandle;
    if id == "global-hotkeys:reset" {
        LISTEN.set(None);
        save(&zp::default_hotkey_bindings());
        return true;
    }
    let Some(action) = id.strip_prefix("global-hotkeys:act=") else {
        return false;
    };
    let mut all = zp::saved_hotkey_bindings();
    let Some(i) = all.iter().position(|(a, _)| a == action) else {
        return false;
    };
    if which == 2 {
        LISTEN.set(None);
        all[i].1.clear();
        save(&all);
        return true;
    }
    LISTEN.set((STOPPED.take() != Some(i)).then_some(i));
    let k = w.global::<crate::ui::Keys>();
    k.set_home_rev(k.get_home_rev() + 1);
    true
}

/// Klik gdziekolwiek kończy łapanie skrótu; inaczej okno połykałoby klawisze na każdej stronie.
/// Zwraca, czy coś było łapane. Klik w ten sam przycisk dostaje jeszcze `press`, więc `STOPPED` pamięta numer.
pub fn stop_listening() -> bool {
    STOPPED.set(LISTEN.take());
    STOPPED.get().is_some()
}

/// Fizyczny klawisz jak KeyboardEvent.code; bez modyfikatora tylko klawisze F.
fn accelerator(key: KeyCode, m: ModifiersState) -> Option<String> {
    use KeyCode::*;
    if matches!(
        key,
        ControlLeft | ControlRight | AltLeft | AltRight | ShiftLeft | ShiftRight | SuperLeft | SuperRight
    ) {
        return None;
    }
    // nazwy KeyCode w winit to te same nazwy z normy W3C
    let code = format!("{key:?}");
    let f_key = code.starts_with('F') && code[1..].parse::<u8>().is_ok();
    if m.is_empty() && !f_key {
        return None;
    }
    let reserved = (m.control_key() || m.super_key()) && !m.alt_key() && !m.shift_key();
    if reserved && matches!(key, KeyC | KeyV | KeyA | KeyQ | KeyW) {
        return None;
    }
    let mut parts: Vec<&str> = [
        (m.control_key(), "Ctrl"),
        (m.alt_key(), "Alt"),
        (m.shift_key(), "Shift"),
        (m.super_key(), "Super"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    parts.push(&code);
    Some(parts.join("+"))
}

/// Klawisze z winit, zanim zobaczy je okno: Slint oddaje sam znak, a Ctrl+Alt+A na polskim układzie to „ą”.
/// Zwraca true, gdy klawisz należy do łapanego skrótu.
pub fn key(event: &WindowEvent) -> bool {
    let (code, down) = match event {
        WindowEvent::ModifiersChanged(m) => {
            MODS.set(m.state());
            return false;
        }
        WindowEvent::KeyboardInput { event, .. } => match event.physical_key {
            PhysicalKey::Code(c) => (c, event.state.is_pressed()),
            PhysicalKey::Unidentified(_) => return false,
        },
        _ => return false,
    };
    // prawy Alt to dla Windows Ctrl+Alt, choć winit nie zgłasza wtedy żadnego z nich
    if cfg!(windows) && code == KeyCode::AltRight {
        ALT_GR.set(down);
    }
    let Some(i) = LISTEN.get().filter(|_| down && code != KeyCode::Tab) else {
        return false;
    };
    if code == KeyCode::Escape {
        LISTEN.set(None);
        crate::settings::refresh();
        return true;
    }
    let mut mods = MODS.get();
    if ALT_GR.get() {
        mods |= ModifiersState::CONTROL | ModifiersState::ALT;
    }
    let Some(acc) = accelerator(code, mods) else {
        return !matches!(
            code,
            KeyCode::ControlLeft | KeyCode::ControlRight | KeyCode::AltLeft | KeyCode::AltRight
                | KeyCode::ShiftLeft | KeyCode::ShiftRight | KeyCode::SuperLeft | KeyCode::SuperRight
        );
    };
    LISTEN.set(None);
    let mut all = zp::saved_hotkey_bindings();
    for (_, a) in all.iter_mut().filter(|(_, a)| *a == acc) {
        a.clear();
    }
    all[i].1 = acc;
    save(&all);
    crate::settings::refresh();
    true
}

#[cfg(test)]
mod tests {
    use super::accelerator;
    use winit::keyboard::{KeyCode as K, ModifiersState as M};

    #[test]
    fn accelerators_use_key_codes() {
        let got = |k, m| accelerator(k, m);
        assert_eq!(got(K::KeyP, M::CONTROL | M::SHIFT).as_deref(), Some("Ctrl+Shift+KeyP"));
        assert_eq!(got(K::F9, M::empty()).as_deref(), Some("F9"));
        assert_eq!(got(K::KeyK, M::empty()), None);
        assert_eq!(got(K::KeyC, M::CONTROL), None);
        assert_eq!(got(K::Space, M::CONTROL | M::ALT).as_deref(), Some("Ctrl+Alt+Space"));
        // „ą” na polskim układzie
        assert_eq!(got(K::KeyA, M::CONTROL | M::ALT).as_deref(), Some("Ctrl+Alt+KeyA"));
        assert_eq!(got(K::ControlLeft, M::CONTROL), None);
        assert!(zenith_player_lib::parse_accelerator("Ctrl+Alt+BracketLeft").is_some());
    }
}
