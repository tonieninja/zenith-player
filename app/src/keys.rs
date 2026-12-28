// Skróty w oknie: te same akcje, klawisze i zapis zenith_window_keys.
use crate::ui::{AppWindow, Keys, Nav, Now, Queue, SetItem, SetRow};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib::{self as zp, prefs};

struct Action {
    id: &'static str,
    keys: &'static [&'static str],
    /// Przytrzymany klawisz powtarza akcję.
    repeat: bool,
    /// Działa też podczas pisania, o ile skrót ma Ctrl albo jest klawiszem F.
    typing: bool,
}

const fn a(id: &'static str, keys: &'static [&'static str], repeat: bool, typing: bool) -> Action {
    Action {
        id,
        keys,
        repeat,
        typing,
    }
}

// jak w Spotify: same strzałki przewijają listy, utwory i głośność są pod Ctrl, Alt to wstecz i dalej
const ACTIONS: &[Action] = &[
    a("toggle-play", &["Space"], false, false),
    a("next", &["Ctrl+ArrowRight", "N"], true, false),
    a("prev", &["Ctrl+ArrowLeft", "P"], true, false),
    a("seek-forward", &["Shift+ArrowRight"], true, false),
    a("seek-back", &["Shift+ArrowLeft"], true, false),
    a("next-chapter", &["Ctrl+Shift+ArrowRight"], true, false),
    a("prev-chapter", &["Ctrl+Shift+ArrowLeft"], true, false),
    a("volume-up", &["Ctrl+ArrowUp"], true, false),
    a("volume-down", &["Ctrl+ArrowDown"], true, false),
    a("mute", &["M"], false, false),
    a("swap-output", &["O"], false, false),
    a("like", &["L"], false, false),
    a("dislike", &["Shift+L"], false, false),
    a("toggle-shuffle", &["S"], false, false),
    a("cycle-loop", &["R"], false, false),
    a("palette", &["Ctrl+K"], false, true),
    a("search", &["/"], false, true),
    a("find", &["Ctrl+F"], false, true),
    a("recognize", &[], false, false),
    a("nav-back", &["Alt+ArrowLeft"], true, false),
    a("nav-forward", &["Alt+ArrowRight"], true, false),
    a("now-playing", &["I"], false, false),
    a("queue", &["Q"], false, false),
    a("bell", &["B"], false, false),
    a("fullscreen", &["F11"], false, true),
    a("mini-player", &[], false, false),
    a("sleep", &[], false, false),
    a("settings", &["Ctrl+,"], false, true),
    a("zoom-in", &["Ctrl+Plus", "Ctrl+="], true, true),
    a("zoom-out", &["Ctrl+-"], true, true),
    a("zoom-reset", &["Ctrl+0"], false, true),
    a("nerd-stats", &["Shift+I"], false, false),
    a("shortcuts", &["?"], false, false),
];

const STORE: &str = "zenith_window_keys";

thread_local! {
    static BINDINGS: RefCell<Option<Vec<Vec<String>>>> = const { RefCell::new(None) };
    // akcja, do której edytor w ustawieniach łapie następny skrót
    static LISTEN: Cell<Option<usize>> = const { Cell::new(None) };
    static STOPPED: Cell<Option<usize>> = const { Cell::new(None) };
    // przycisk „+”, do którego fokus wraca po złapaniu skrótu
    static BACK: RefCell<i_slint_core::item_tree::ItemWeak> = RefCell::default();
    // litera z miejsca ostatniego klawisza (e.code), niezależna od układu klawiatury
    static PLACE: Cell<Option<char>> = const { Cell::new(None) };
}

// pierwsze akcje to grupa „Odtwarzanie” (PLAYBACK), reszta „Okno”
const PLAYBACK: usize = 15;

/// Zapisane są tylko zmienione akcje, a skrót użytkownika wygrywa z domyślnym innej akcji.
fn bindings_from(saved: &serde_json::Value) -> Vec<Vec<String>> {
    let own = |id: &str| -> Option<Vec<String>> {
        saved.get(id)?.as_array().map(|keys| {
            keys.iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect()
        })
    };
    let taken: Vec<String> = ACTIONS.iter().filter_map(|x| own(x.id)).flatten().collect();
    ACTIONS
        .iter()
        .map(|x| {
            own(x.id).unwrap_or_else(|| {
                x.keys
                    .iter()
                    .filter(|k| !taken.iter().any(|t| t == *k))
                    .map(|k| k.to_string())
                    .collect()
            })
        })
        .collect()
}

fn all() -> Vec<Vec<String>> {
    BINDINGS.with(|b| {
        b.borrow_mut()
            .get_or_insert_with(|| {
                let saved = prefs::value(STORE)
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                bindings_from(&saved)
            })
            .clone()
    })
}

fn action_of(combo: &str) -> Option<&'static Action> {
    ACTIONS
        .iter()
        .zip(all())
        .find(|(_, keys)| keys.iter().any(|k| k == combo))
        .map(|(x, _)| x)
}

/// save: zapisane są tylko akcje inne niż domyślne, więc nowe domyślne skróty dojdą po aktualizacji.
fn save(next: Option<Vec<Vec<String>>>) {
    match &next {
        Some(all) => {
            let changed: serde_json::Map<String, serde_json::Value> = ACTIONS
                .iter()
                .zip(all)
                .filter(|(x, keys)| keys.iter().map(String::as_str).ne(x.keys.iter().copied()))
                .map(|(x, keys)| (x.id.to_string(), serde_json::json!(keys)))
                .collect();
            prefs::put(STORE, &serde_json::Value::Object(changed).to_string());
        }
        None => prefs::clear(STORE),
    }
    BINDINGS.with(|b| *b.borrow_mut() = next);
    if let Some(w) = MAIN.with(|m| m.borrow().upgrade()) {
        palette_chip(&w);
    }
}

/// Klawisz przechodzi do akcji `to`; zwraca akcję, która go straciła.
fn add_key(to: usize, combo: &str) -> Option<usize> {
    let mut all = all();
    let from = (0..all.len()).find(|&i| i != to && all[i].iter().any(|k| k == combo));
    if let Some(f) = from {
        all[f].retain(|k| k != combo);
    }
    all[to].retain(|k| k != combo);
    all[to].push(combo.to_string());
    save(Some(all));
    from
}

// RESERVED: klawisze list, pól i okna dialogowego oraz schowka nie dają się przypisać
fn reserved(combo: &str) -> bool {
    let base = combo.strip_prefix("Shift+").unwrap_or(combo);
    matches!(base, "Escape" | "Tab" | "Enter" | "NumpadEnter")
        || (combo.starts_with("Arrow") || combo.starts_with("Page"))
        || matches!(combo, "Home" | "End" | "Alt+F4" | "Ctrl+Shift+V" | "Ctrl+Shift+Z")
        // menu wiersza, zaznaczanie i przestawianie na liście
        || matches!(combo, "Shift+F10" | "Ctrl+Space" | "Alt+ArrowUp" | "Alt+ArrowDown")
        || combo
            .strip_prefix("Ctrl+")
            .is_some_and(|k| matches!(k, "A" | "C" | "V" | "X" | "Y" | "Z"))
}

/// „Ctrl + →”, na macOS symbole modyfikatorów.
pub fn pretty(combo: &str) -> String {
    let text = combo
        .split('+')
        .map(|p| match p {
            "ArrowLeft" => "←",
            "ArrowRight" => "→",
            "ArrowUp" => "↑",
            "ArrowDown" => "↓",
            "Plus" => "+",
            _ => p,
        })
        .collect::<Vec<_>>()
        .join(" + ");
    if cfg!(target_os = "macos") {
        text.replace("Ctrl", "⌘").replace("Alt", "⌥").replace("Shift", "⇧")
    } else {
        text
    }
}

/// Pierwszy skrót akcji do podpisu; pusty, gdy żadnego nie ma.
pub fn first(id: &str) -> String {
    let i = ACTIONS.iter().position(|a| a.id == id);
    i.and_then(|i| all()[i].first().map(|k| pretty(k)))
        .unwrap_or_default()
}

fn label(id: &str) -> &'static str {
    match id {
        "toggle-play" => "hkAction_toggle_play",
        "next" => "hkAction_next",
        "prev" => "hkAction_prev",
        "seek-forward" => "hkAction_seek_forward",
        "seek-back" => "hkAction_seek_back",
        "next-chapter" => "hkAction_next_chapter",
        "prev-chapter" => "hkAction_prev_chapter",
        "volume-up" => "hkAction_volume_up",
        "volume-down" => "hkAction_volume_down",
        "mute" => "mute",
        "swap-output" => "hkAction_swap_output",
        "like" => "hkAction_like",
        "dislike" => "hkAction_dislike",
        "toggle-shuffle" => "shuffle",
        "cycle-loop" => "loop",
        "palette" => "paletteTitle",
        "search" => "hkAction_search",
        "find" => "hkAction_find",
        "recognize" => "hkAction_recognize",
        "nav-back" => "back",
        "nav-forward" => "navForward",
        "now-playing" => "nowPlaying",
        "queue" => "openQueue",
        "bell" => "bellTitle",
        "fullscreen" => "fullScreen",
        "mini-player" => "pluginName_mini-player",
        "sleep" => "sleepTimer",
        "settings" => "settings",
        "zoom-in" => "zoomIn",
        "zoom-out" => "zoomOut",
        "zoom-reset" => "zoomReset",
        "nerd-stats" => "nerdStats",
        _ => "pluginName_keyboard-shortcuts",
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Podpowiedź, dwie grupy akcji, stałe klawisze i przywrócenie domyślnych.
pub fn rows() -> Vec<SetRow> {
    let row = |id: &str| SetRow {
        id: format!("keyboard-shortcuts:{id}").into(),
        sub: 1,
        ..SetRow::default()
    };
    let head = |key: &str| SetRow {
        name: tr(key).into(),
        ..row(key)
    };
    let listening = LISTEN.get();
    let all = all();
    let mut rows = vec![SetRow {
        desc: tr("hkWindowHint").into(),
        first: true,
        ..row("hint")
    }];
    rows.push(head("settingsCat_playback"));
    for (i, (x, keys)) in ACTIONS.iter().zip(&all).enumerate() {
        if i == PLAYBACK {
            rows.push(head("hkWindow"));
        }
        let clear = tr("hkClear");
        let items: Vec<SetItem> = keys
            .iter()
            .map(|k| SetItem {
                title: pretty(k).into(),
                note: "".into(),
                button: clear.as_str().into(),
                ..SetItem::default()
            })
            .collect();
        rows.push(SetRow {
            kind: 3,
            name: tr(label(x.id)).into(),
            button: tr(if listening == Some(i) { "hkPress" } else { "hkAdd" }).into(),
            primary: listening == Some(i),
            chips: !items.is_empty(),
            items: ModelRc::new(VecModel::from(items)),
            ..row(&format!("act={}", x.id))
        });
    }
    let fixed = [
        ("Esc", "hkEscape"),
        ("↑ ↓ ← →", "hkMoveRows"),
        ("Shift+↑ / Shift+↓", "hkExtendRows"),
        ("Ctrl+Space", "hkPickRow"),
        ("Ctrl+A", "hkSelectAll"),
        ("Alt+↑ / Alt+↓", "hkMoveQueue"),
        ("Delete", "hkRemoveRow"),
        ("Shift+F10", "hkRowMenu"),
        ("PageUp / PageDown", "hkScrollPage"),
        ("Home / End", "hkScrollEnds"),
        ("Ctrl+V", "hkPasteLink"),
        ("0–9", "hkSeekPart"),
    ];
    for (keys, what) in fixed {
        rows.push(SetRow {
            kind: 6,
            name: tr(what).into(),
            value: keys.split(" / ").map(pretty).collect::<Vec<_>>().join(" / ").into(),
            ..row(what)
        });
    }
    rows.push(SetRow {
        kind: 3,
        button: tr("hkReset").into(),
        last: true,
        ..row("reset")
    });
    rows
}

fn index_of(id: &str) -> Option<usize> {
    let act = id.strip_prefix("keyboard-shortcuts:act=")?;
    ACTIONS.iter().position(|x| x.id == act)
}

/// Przycisk panelu: „+” zaczyna łapanie skrótu, drugi klik je przerywa.
pub fn settings_press(w: &AppWindow, id: &str) -> bool {
    if id == "keyboard-shortcuts:reset" {
        LISTEN.set(None);
        save(None);
        return true;
    }
    let Some(i) = index_of(id) else {
        return false;
    };
    LISTEN.set((STOPPED.take() != Some(i)).then_some(i));
    BACK.set(i_slint_core::window::WindowInner::from_pub(w.window()).focus_item.borrow().clone());
    // klawisze idą do głównego FocusScope, nie do pola szukania ustawień
    let k = w.global::<Keys>();
    k.set_home_rev(k.get_home_rev() + 1);
    true
}

/// Klik gdziekolwiek kończy łapanie skrótu; inaczej okno połykałoby klawisze na każdej stronie.
/// Zwraca, czy coś było łapane. Klik w ten sam przycisk dostaje jeszcze `press`, więc `STOPPED` pamięta numer.
pub fn stop_listening() -> bool {
    STOPPED.set(LISTEN.take());
    STOPPED.get().is_some()
}

/// Klik w skrót usuwa go z akcji.
pub fn settings_item(id: &str, n: usize) -> bool {
    let Some(i) = index_of(id) else {
        return false;
    };
    let mut all = all();
    if n < all[i].len() {
        all[i].remove(n);
        save(Some(all));
    }
    true
}

/// Łapanie skrótu w edytorze; Tab przechodzi dalej, Esc przerywa, a po zarezerwowanym klawiszu czeka na inny.
fn capture(i: usize, combo: Option<String>) -> bool {
    let Some(combo) = combo else {
        return true;
    };
    if combo == "Tab" || combo == "Shift+Tab" {
        return false;
    }
    if combo != "Escape" && reserved(&combo) {
        crate::toast::push(&tr("hkReserved"), crate::toast::Tone::Info);
        return true;
    }
    LISTEN.set(None);
    if combo != "Escape" {
        if let Some(from) = add_key(i, &combo) {
            let text = tr("hkMoved")
                .replace("{key}", &pretty(&combo))
                .replace("{name}", &tr(label(ACTIONS[from].id)));
            crate::toast::push(&text, crate::toast::Tone::Info);
        }
    }
    crate::settings::refresh();
    if let Some(w) = crate::settings::window() {
        crate::menu::hand_back(&w, &BACK.take());
    }
    true
}

thread_local! {
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

/// Pierwszy skrót palety w polu szukania albo nic, gdy go wyłączono.
fn palette_chip(w: &AppWindow) {
    let at = ACTIONS.iter().position(|x| x.id == "palette");
    let first = at.and_then(|i| all().get(i).and_then(|k| k.first().cloned()));
    w.global::<crate::ui::Find>().set_palette_key(first.map(|k| pretty(&k)).unwrap_or_default().into());
}

/// „Ctrl+Shift+K”; znak bez wielkości liter (np. „?”) ma już Shift w sobie.
fn combo(text: &str, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    let mut chars = text.chars();
    let (c, more) = (chars.next()?, chars.next().is_some());
    let named = match c {
        ' ' => Some("Space".to_string()),
        '\u{8}' => Some("Backspace".into()),
        '\t' => Some("Tab".into()),
        '\n' | '\r' => Some("Enter".into()),
        '\u{1b}' => Some("Escape".into()),
        '\u{7f}' => Some("Delete".into()),
        '\u{F700}' => Some("ArrowUp".into()),
        '\u{F701}' => Some("ArrowDown".into()),
        '\u{F702}' => Some("ArrowLeft".into()),
        '\u{F703}' => Some("ArrowRight".into()),
        '\u{F704}'..='\u{F71B}' => Some(format!("F{}", c as u32 - 0xF704 + 1)),
        '\u{F727}' => Some("Insert".into()),
        '\u{F729}' => Some("Home".into()),
        '\u{F72B}' => Some("End".into()),
        '\u{F72C}' => Some("PageUp".into()),
        '\u{F72D}' => Some("PageDown".into()),
        _ => None,
    };
    let (name, symbol) = match named {
        Some(n) => (n, false),
        // modyfikatory i inne klawisze bez znaku
        None if more || c.is_control() || ('\u{E000}'..='\u{F8FF}').contains(&c) => return None,
        None if c == '+' => ("Plus".into(), true),
        None => {
            let up: String = c.to_uppercase().collect();
            let lower: String = c.to_lowercase().collect();
            (up.clone(), up == lower)
        }
    };
    let mut out = String::new();
    if ctrl {
        out.push_str("Ctrl+");
    }
    if alt {
        out.push_str("Alt+");
    }
    if shift && !symbol {
        out.push_str("Shift+");
    }
    out.push_str(&name);
    Some(out)
}

// Ctrl+Alt to także AltGr, którym wpisuje się polskie litery
fn while_typing(combo: &str) -> bool {
    let rest = combo
        .strip_prefix("Ctrl+")
        .map(|r| r.strip_prefix("Shift+").unwrap_or(r));
    let one = |s: &str| !s.contains('+') && s.chars().count() == 1 || s == "Plus";
    rest.is_some_and(one)
        || combo
            .strip_prefix('F')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Pole tekstowe z fokusem: wtedy działają tylko skróty z Ctrl i klawisze F.
pub fn typing(w: &AppWindow) -> bool {
    let inner = i_slint_core::window::WindowInner::from_pub(w.window());
    let item = inner.focus_item.borrow().upgrade();
    item.is_some_and(|i| i.downcast::<i_slint_core::items::TextInput>().is_some())
}

pub fn placed(key: winit::keyboard::PhysicalKey) {
    let name = format!("{key:?}");
    // „Code(KeyK)” to litera K z układu US
    let letter = name.split_once("Key").and_then(|(_, k)| k.chars().next()).filter(char::is_ascii_uppercase);
    PLACE.set(letter);
}

/// Litera cyrylicy, greki albo hebrajska nie ma swojego skrótu, więc liczy się miejsce klawisza.
fn latin(text: &str, place: Option<char>) -> String {
    let c = text.chars().next().unwrap_or(' ');
    match place {
        Some(k) if c.is_alphabetic() && c >= '\u{370}' => k.to_string(),
        _ => text.to_string(),
    }
}

fn press(w: &AppWindow, text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool, repeat: bool) -> bool {
    // Cmd na macOS działa jak Ctrl
    let combo = combo(&latin(text, PLACE.get()), ctrl || meta, alt, shift);
    if let Some(i) = LISTEN.get() {
        return capture(i, combo);
    }
    let Some(combo) = combo else {
        return false;
    };
    if modal(w) {
        return combo == "Escape" && close_top(w);
    }
    if combo == "Escape" {
        return escape(w);
    }
    if combo == "Ctrl+A" && !typing(w) && selection(w, true) {
        return true;
    }
    let Some(x) = action_of(&combo) else {
        if !typing(w) && (crate::rows::press(w, &combo) || scroll(w, &combo)) {
            return true;
        }
        // jak na YouTube: cyfra skacze do tylu dziesiątych utworu
        let part = combo.parse::<u8>().ok().filter(|n| *n < 10 && !typing(w));
        if let Some(n) = part {
            crate::player::seek_part(f64::from(n) / 10.0);
        }
        if combo == "Ctrl+V" && !typing(w) {
            crate::suggest::paste();
        }
        return part.is_some();
    };
    if typing(w) && !(x.typing && while_typing(&combo)) {
        return false;
    }
    if repeat && !x.repeat {
        return true;
    }
    run(w, x.id);
    true
}

/// Przesunięcie treści w px logicznych dla klawisza, jak w Chromium; `view` to wysokość widoku.
fn scroll_step(combo: &str, view: f32) -> Option<f32> {
    // Home i End idą dalej niż najdłuższa lista, a Flickable przycina je do końca treści
    let far = 1e8;
    Some(match combo {
        "ArrowDown" => -40.0,
        "ArrowUp" => 40.0,
        "PageDown" => -(view * 0.875),
        "PageUp" => view * 0.875,
        "End" => -far,
        "Home" => far,
        _ => return None,
    })
}

/// Klawisze przewijania idą drogą kółka, więc działają w każdym widoku: pod wskaźnikiem, a poza treścią na jej środku.
fn scroll(w: &AppWindow, combo: &str) -> bool {
    use i_slint_core::input::{BackendMouseEvent, TouchPhase};
    use slint::platform::WindowEvent;
    let window = w.window();
    let k = window.scale_factor();
    let size = window.size().to_logical(k);
    let (left, top) = (w.get_sidebar_w(), w.global::<crate::ui::Theme>().get_titlebar_h());
    let (right, bottom) = (size.width - w.get_dock_w(), size.height - w.get_player_h());
    // kolejka z klawiaturą przewija się też wtedy, gdy wskaźnik stoi nad treścią; 82 px to jej stopka
    let list = crate::rows::in_queue(w).then(|| w.global::<Queue>().get_list_top());
    let view = list.map_or(bottom - top, |y| bottom - y - 82.0);
    let Some(delta_y) = scroll_step(combo, view.max(80.0)) else { return false };
    let (x, y) = crate::menu::cursor();
    let (x, y) = ((x / f64::from(k)) as f32, (y / f64::from(k)) as f32);
    let inside = list.is_none() && x > left && x < size.width && y > top && y < bottom;
    let (px, py) = match list {
        Some(top) => (size.width - 190.0, top + 30.0),
        None if inside => (x, y),
        None => ((left + right) / 2.0, (top + bottom) / 2.0),
    };
    let wheel = BackendMouseEvent::Wheel {
        position: i_slint_core::lengths::LogicalPoint::new(px, py),
        delta_x: 0.0,
        delta_y,
        phase: TouchPhase::Moved,
    };
    let _ = window.dispatch_event_with_result(WindowEvent::internal(wheel));
    if !inside {
        // środek treści dostał też najechanie, a wskaźnik jest gdzie indziej
        let position = slint::LogicalPosition::new(x, y);
        let _ = window.dispatch_event_with_result(WindowEvent::PointerMoved { position });
    }
    // strzałki idą dalej od wiersza, do którego doszła lista, a nie od pierwszego widocznego
    if let Some(i) = list.and_then(|_| crate::queue::edge(combo)) {
        crate::rows::at(w, "queue", i);
        w.global::<crate::ui::Rows>().set_on(true);
    }
    true
}

/// Zaznaczenie na liście leżącej na wierzchu; fałsz, gdy nic na niej nie jest zaznaczone.
fn selection(w: &AppWindow, all: bool) -> bool {
    use crate::ui::{Coll, Lib, Results};
    macro_rules! on {
        ($list:expr) => {{
            let list = $list;
            let any = list.get_picked() > 0;
            match any {
                true if all => list.invoke_pick_all(),
                true => list.invoke_unpick(),
                false => {}
            }
            any
        }};
    }
    let first = crate::rows::in_queue(w);
    if first && on!(w.global::<Queue>()) {
        return true;
    }
    if drawer(w) {
        return false;
    }
    let page = match w.global::<Nav>().get_tab().as_str() {
        "library" => on!(w.global::<Lib>()),
        "collection" => on!(w.global::<Coll>()),
        "search" => on!(w.global::<Results>()),
        _ => false,
    };
    page || !first && on!(w.global::<Queue>())
}

/// Kolejka leży na treści; przypięta stoi obok i niczego nie zasłania.
fn drawer(w: &AppWindow) -> bool {
    w.global::<Queue>().get_open() && w.get_dock_w() == 0.0
}

/// Escape cofa o krok: przerywa logowanie, zdejmuje zaznaczenie, zamyka efekty, kolejkę albo szukanie tekstu,
/// a z odtwarzacza wraca na poprzednią stronę.
fn escape(w: &AppWindow) -> bool {
    let lyrics = w.global::<crate::ui::Lyrics>();
    if w.global::<crate::ui::Top>().get_login_busy() {
        crate::account::cancel_login();
    } else if drawer(w) {
        if typing(w) || !selection(w, false) {
            crate::queue::toggle(w);
        }
    } else if w.global::<crate::ui::Fx>().get_open() {
        w.global::<crate::ui::Fx>().set_open(false);
    } else if lyrics.get_asking() && lyrics.get_state() != 3 && w.global::<Nav>().get_tab() == "player" {
        lyrics.invoke_cancel_search();
        // pole tekstowe znika razem z formularzem, a klawisze zostałyby przy nim
        let k = w.global::<Keys>();
        k.set_home_rev(k.get_home_rev() + 1);
    } else if crate::cinema::on() {
        crate::cinema::toggle(w);
    } else if !typing(w) && selection(w, false) {
    } else if w.global::<Nav>().get_tab() == "player" && !typing(w) {
        crate::playerview::toggle(w);
    } else {
        return false;
    }
    true
}

fn find(w: &AppWindow, here: bool) {
    let tab = w.global::<Nav>().get_tab();
    // otwarta lista ma własne szukanie i to ono odpowiada na Ctrl+F; „/” zawsze szuka w YouTube Music
    let field = match tab.as_str() {
        _ if here && crate::rows::in_queue(w) => "queue",
        "collection" | "library" | "settings" if here => tab.as_str(),
        _ => "search",
    };
    let k = w.global::<Keys>();
    k.set_find_in(field.into());
    k.set_find_rev(k.get_find_rev() + 1);
}

/// Akcje palety (bez palety i szukania, bo paleta sama szuka): id, podpis, podpis angielski, pierwszy skrót.
pub fn palette_actions() -> Vec<(&'static str, String, String, String)> {
    thread_local! {
        // texts("en") wypiera z pamięci bieżący język, a paleta odświeża się kilka razy na każdy klawisz
        static EN: std::cell::OnceCell<Vec<String>> = const { std::cell::OnceCell::new() };
    }
    let en = EN.with(|c| {
        c.get_or_init(|| {
            let en = zp::i18n::texts("en");
            ACTIONS.iter().map(|a| en.find(label(a.id)).unwrap_or_default().to_string()).collect()
        })
        .clone()
    });
    ACTIONS
        .iter()
        .zip(all())
        .zip(en)
        .filter(|((a, _), _)| !matches!(a.id, "palette" | "search"))
        .map(|((a, keys), en)| {
            let combo = keys.first().map(|k| pretty(k)).unwrap_or_default();
            (a.id, tr(label(a.id)), en, combo)
        })
        .collect()
}

/// Otwarte okno dialogowe blokuje skróty.
pub fn modal(w: &AppWindow) -> bool {
    w.global::<crate::ui::Pm>().get_open()
        || w.global::<crate::ui::Onb>().get_open()
        || w.global::<crate::ui::Mv>().get_open()
        || w.global::<crate::ui::LibDlg>().get_open()
        || w.global::<crate::ui::RadioMany>().get_open()
        || w.global::<crate::ui::Lic>().get_open()
        || w.global::<crate::ui::Pick>().get_open()
        || w.global::<crate::ui::Studio>().get_open()
        || w.global::<crate::ui::Upd>().get_open()
        || w.global::<crate::ui::Form>().get_open()
}

/// Zamyka okno leżące najwyżej, kolejność jak warstwy w app.slint.
fn close_top(w: &AppWindow) -> bool {
    use crate::ui::{Form, Lic, LibDlg, Mv, Onb, Pick, Pm, RadioMany, Studio, Upd};
    if w.global::<Form>().get_open() {
        w.global::<Form>().invoke_close();
    } else if w.global::<Pick>().get_open() {
        w.global::<Pick>().invoke_cancel();
    } else if w.global::<RadioMany>().get_open() {
        w.global::<RadioMany>().invoke_close();
    } else if w.global::<LibDlg>().get_open() {
        w.global::<LibDlg>().invoke_close();
    } else if w.global::<Studio>().get_open() {
        w.global::<Studio>().invoke_act("close".into());
    } else if w.global::<Upd>().get_open() {
        w.global::<Upd>().invoke_answer(0);
    } else if w.global::<Lic>().get_open() {
        w.global::<Lic>().invoke_close();
    } else if w.global::<Mv>().get_open() {
        let mv = w.global::<Mv>();
        // trwającego eksportu Escape nie przerywa
        if mv.get_mode() != "export" || mv.get_ex_phase() != 1 {
            mv.invoke_close();
        }
    } else if w.global::<Onb>().get_open() {
        if w.global::<Onb>().get_phase() > 0 {
            w.global::<Onb>().invoke_finish();
        }
    } else if w.global::<Pm>().get_confirm() {
        w.global::<Pm>().invoke_confirm_no();
    } else {
        w.global::<Pm>().invoke_dismiss();
    }
    true
}

pub fn run(w: &AppWindow, id: &str) {
    if matches!(id, "palette" | "search" | "find") {
        // lista podpowiedzi leży pod oknami modalnymi
        if modal(w) {
            return;
        }
        // pole szukania siedzi w pasku tytułu, którego scena odtwarzacza nie pokazuje
        if crate::cinema::on() {
            crate::cinema::toggle(w);
        }
        if crate::cinema::stage() {
            crate::playerview::toggle(w);
        }
    }
    match id {
        "toggle-play" | "next" | "prev" | "mute" | "cycle-loop" => crate::player::on_action(id),
        "toggle-shuffle" => crate::player::on_action("shuffle"),
        "queue" => crate::player::on_action("queue"),
        "bell" => crate::bell::open_home(w),
        "seek-forward" | "seek-back" => zp::tray_action(id),
        "next-chapter" | "prev-chapter" => crate::marks::jump(id == "next-chapter"),
        "volume-up" => crate::player::step_volume(1.0),
        "volume-down" => crate::player::step_volume(-1.0),
        "like" => crate::favorites::toggle(),
        "dislike" => crate::favorites::toggle_dislike(),
        "recognize" | "swap-output" => zp::tray_action(id),
        "search" => find(w, false),
        "find" => find(w, true),
        "palette" => crate::suggest::palette(w),
        "nav-back" => w.global::<Nav>().invoke_go("back".into()),
        "nav-forward" => w.global::<Nav>().invoke_go("forward".into()),
        "now-playing" => {
            if w.global::<Nav>().get_tab() == "player" || w.global::<Now>().get_has_track() {
                crate::playerview::toggle(w);
            }
        }
        "settings" => w.global::<Nav>().invoke_go("settings".into()),
        "zoom-in" => crate::settings::zoom_by(w, 1),
        "zoom-out" => crate::settings::zoom_by(w, -1),
        "zoom-reset" => crate::settings::set_zoom(w, 1.0),
        "fullscreen" => crate::cinema::toggle(w),
        "nerd-stats" => crate::nerd::toggle(w),
        "mini-player" => crate::settings::toggle_entry("mini-player"),
        "sleep" => {
            let now = w.global::<Now>();
            now.set_sleep_ask(now.get_sleep_ask() + 1);
        }
        // edycja skrótów w ustawieniach zamiast osobnego okna
        "shortcuts" => w.global::<Nav>().invoke_go("settings:shortcuts:keyboard-shortcuts".into()),
        _ => {}
    }
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    palette_chip(w);
    let weak = w.as_weak();
    #[cfg(windows)]
    let under = std::cell::Cell::new(false);
    w.global::<Keys>().on_modal(move |on| {
        i_slint_core::set_modal(on);
        if let Some(w) = weak.upgrade() {
            crate::veil::all(&w);
            // okno nad oknem zastaje warstwy już przygaszone
            #[cfg(windows)]
            if under.replace(on) != on {
                crate::nerd::copy::under_modal(&w, on);
            }
        }
    });
    let weak = w.as_weak();
    w.global::<Keys>()
        .on_press(move |text, ctrl, alt, shift, meta, repeat| {
            weak.upgrade()
                .is_some_and(|w| press(&w, &text, ctrl, alt, shift, meta, repeat))
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_russian_layout_keeps_the_shortcuts() {
        assert_eq!(latin("л", Some('K')), "K");
        assert_eq!(combo(&latin("л", Some('K')), true, false, false).as_deref(), Some("Ctrl+K"));
        // polskie litery i klawisze bez znaku zostają, jakie były
        assert_eq!(latin("ł", Some('L')), "ł");
        assert_eq!(latin("\u{F700}", Some('K')), "\u{F700}");
        assert_eq!(latin("k", None), "k");
    }

    #[test]
    fn combos_match_the_browser_names() {
        assert_eq!(combo(" ", false, false, false).as_deref(), Some("Space"));
        assert_eq!(combo("l", false, false, false).as_deref(), Some("L"));
        assert_eq!(combo("L", false, false, true).as_deref(), Some("Shift+L"));
        assert_eq!(combo("?", false, false, true).as_deref(), Some("?"));
        assert_eq!(combo("+", true, false, true).as_deref(), Some("Ctrl+Plus"));
        assert_eq!(combo("=", true, false, false).as_deref(), Some("Ctrl+="));
        assert_eq!(combo("\u{F703}", true, false, true).as_deref(), Some("Ctrl+Shift+ArrowRight"));
        assert_eq!(combo("\u{F70E}", false, false, false).as_deref(), Some("F11"));
        assert_eq!(combo("\u{10}", false, false, true), None);
        assert!(while_typing("Ctrl+K") && while_typing("Ctrl+Plus") && while_typing("F11"));
        assert!(!while_typing("Ctrl+ArrowUp") && !while_typing("/") && !while_typing("Space"));
    }

    #[test]
    fn plain_arrows_and_page_keys_scroll() {
        assert_eq!(scroll_step("ArrowDown", 800.0), Some(-40.0));
        assert_eq!(scroll_step("PageUp", 800.0), Some(700.0));
        assert!(scroll_step("End", 800.0) < Some(-1e6) && scroll_step("Home", 800.0) > Some(1e6));
        assert_eq!(scroll_step("Ctrl+ArrowDown", 800.0), None);
        assert!(ACTIONS.iter().all(|a| a.keys.iter().all(|k| scroll_step(k, 800.0).is_none())));
    }

    #[test]
    fn own_shortcut_takes_the_key_from_a_default() {
        let saved = serde_json::json!({ "queue": ["N"] });
        let all = bindings_from(&saved);
        let of = |id: &str| &all[ACTIONS.iter().position(|x| x.id == id).unwrap()];
        assert_eq!(of("queue"), &vec!["N".to_string()]);
        assert_eq!(of("next"), &vec!["Ctrl+ArrowRight".to_string()]);
        assert_eq!(of("prev").len(), 2);
    }
}
