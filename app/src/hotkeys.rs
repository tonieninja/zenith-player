// Skróty globalne okna natywnego: te same ustawienia i akcje co w oknie Tauri (zasobnikowe tray_action).
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::RefCell;
use zenith_player_lib as zp;

thread_local! {
    // menedżer musi żyć na wątku okna, bo jego ukryte okno odbiera WM_HOTKEY
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

pub fn install(id: &str) {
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
    for (action, acc) in bindings {
        let Some(hk) = zp::parse_accelerator(&acc) else {
            continue;
        };
        if live.iter().any(|(id, _)| *id == hk.id()) {
            continue;
        }
        match m.register(hk) {
            Ok(()) => live.push((hk.id(), action)),
            Err(e) => zp::diag::debug(format!("[zenith] global shortcut {acc} unavailable: {e}")),
        }
    }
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
