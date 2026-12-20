// Skróty globalne okna natywnego: te same ustawienia i akcje co w oknie Tauri (zasobnikowe tray_action).
use crate::ui::SetRow;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::{Cell, RefCell};
use zenith_player_lib::{self as zp, prefs};

thread_local! {
    // menedżer musi żyć na wątku okna, bo jego ukryte okno odbiera WM_HOTKEY
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
    static ID: RefCell<String> = const { RefCell::new(String::new()) };
    // akcje, których skrótu nie dało się zarejestrować (zajęte przez inny program)
    static TAKEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static LISTEN: Cell<Option<usize>> = const { Cell::new(None) };
}

const STORE: &str = "zenith_global_hotkeys";

pub fn install(id: &str) {
    ID.with(|i| *i.borrow_mut() = id.to_string());
    TAKEN.with(|t| t.borrow_mut().clear());
    if !zp::hotkeys_enabled(id) {
        return;
    }
    let bindings = zp::saved_hotkey_bindings();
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
            zp::tray_action(action);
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

/// HotkeySettings: pole na akcję z „Wyczyść”, zajęte skróty i przywrócenie domyślnych.
pub fn rows() -> Vec<SetRow> {
    let row = |id: &str| SetRow {
        id: format!("global-hotkeys:{id}").into(),
        sub: 1,
        ..SetRow::default()
    };
    let mut rows = Vec::new();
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
    for (i, (action, acc)) in zp::saved_hotkey_bindings().into_iter().enumerate() {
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
    LISTEN.set(if LISTEN.get() == Some(i) { None } else { Some(i) });
    let k = w.global::<crate::ui::Keys>();
    k.set_home_rev(k.get_home_rev() + 1);
    true
}

/// acceleratorFromEvent: nazwy jak KeyboardEvent.code; bez modyfikatora tylko klawisze F.
// shortcut: litera z AltGr (Ctrl+Alt+A daje „ą”) nie ma kodu fizycznego klawisza, więc takiego skrótu nie złapie
fn accelerator(text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Option<String> {
    let mut chars = text.chars();
    let (c, more) = (chars.next()?, chars.next().is_some());
    if more {
        return None;
    }
    let code = match c {
        ' ' => "Space".to_string(),
        '\u{F700}' => "ArrowUp".into(),
        '\u{F701}' => "ArrowDown".into(),
        '\u{F702}' => "ArrowLeft".into(),
        '\u{F703}' => "ArrowRight".into(),
        '\u{F704}'..='\u{F71B}' => format!("F{}", c as u32 - 0xF704 + 1),
        '\u{F727}' => "Insert".into(),
        '\u{F729}' => "Home".into(),
        '\u{F72B}' => "End".into(),
        '\u{F72C}' => "PageUp".into(),
        '\u{F72D}' => "PageDown".into(),
        '\u{7f}' => "Delete".into(),
        '\u{8}' => "Backspace".into(),
        '\n' | '\r' => "Enter".into(),
        'a'..='z' | 'A'..='Z' => format!("Key{}", c.to_ascii_uppercase()),
        '0'..='9' => format!("Digit{c}"),
        '-' => "Minus".into(),
        '=' => "Equal".into(),
        '[' => "BracketLeft".into(),
        ']' => "BracketRight".into(),
        ',' => "Comma".into(),
        '.' => "Period".into(),
        '/' => "Slash".into(),
        ';' => "Semicolon".into(),
        '\'' => "Quote".into(),
        '`' => "Backquote".into(),
        '\\' => "Backslash".into(),
        _ => return None,
    };
    let mut parts: Vec<&str> = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (meta, "Super")]
        .into_iter()
        .filter_map(|(on, m)| on.then_some(m))
        .collect();
    let f_key = code.len() > 1 && code.starts_with('F') && code[1..].chars().all(|d| d.is_ascii_digit());
    if parts.is_empty() && !f_key {
        return None;
    }
    let reserved = (ctrl || meta)
        && !alt
        && !shift
        && matches!(code.as_str(), "KeyC" | "KeyV" | "KeyA" | "KeyQ" | "KeyW");
    parts.push(&code);
    (!reserved).then(|| parts.join("+"))
}

/// Łapanie skrótu w panelu; None, gdy panel niczego nie łapie i klawisz idzie dalej.
pub fn capture(text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Option<bool> {
    let i = LISTEN.get()?;
    if text == "\u{1b}" {
        LISTEN.set(None);
        crate::settings::refresh();
        return Some(true);
    }
    if text == "\t" {
        return Some(false);
    }
    let Some(acc) = accelerator(text, ctrl, alt, shift, meta) else {
        return Some(true);
    };
    LISTEN.set(None);
    let mut all = zp::saved_hotkey_bindings();
    for (_, a) in all.iter_mut().filter(|(_, a)| *a == acc) {
        a.clear();
    }
    all[i].1 = acc;
    save(&all);
    crate::settings::refresh();
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::accelerator;

    #[test]
    fn accelerators_use_key_codes() {
        assert_eq!(accelerator("p", true, false, true, false).as_deref(), Some("Ctrl+Shift+KeyP"));
        assert_eq!(accelerator("\u{F70C}", false, false, false, false).as_deref(), Some("F9"));
        assert_eq!(accelerator("k", false, false, false, false), None);
        assert_eq!(accelerator("c", true, false, false, false), None);
        assert_eq!(accelerator(" ", true, true, false, false).as_deref(), Some("Ctrl+Alt+Space"));
    }
}
