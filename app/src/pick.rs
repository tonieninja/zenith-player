// Okienka wyboru czcionki i koloru z ustawień: podgląd na żywo, cofanie i ostatnio użyte kolory.
use crate::ui::{AppWindow, Pick};
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const RECENT: &str = "zenith_color_recent";
const RECENT_MAX: usize = 9;
pub const FONT: &str = "zenith_font";
pub const LYRICS_FONT: &str = "zenith_lyrics_font";

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    // mysz zgłasza ruch do 1000 razy na sekundę, a każda zmiana koloru maluje całe okno
    static LATER: slint::Timer = slint::Timer::default();
}

#[derive(Default)]
struct St {
    key: &'static str,
    // „Anuluj” przywraca też źródło i drugi kolor, bo zmiana gotowego motywu rusza wszystkie trzy
    before: Vec<(&'static str, Option<String>)>,
    all: Vec<String>,
    names: Vec<String>,
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn save(key: &str, value: Option<&str>) {
    match value.filter(|v| !v.is_empty()) {
        Some(v) => prefs::put(key, v),
        None => prefs::clear(key),
    }
}

fn put(key: &str, value: Option<&str>) {
    if !is_font(key) {
        crate::colors::take_over(key == crate::colors::PRIMARY);
    }
    save(key, value);
    crate::appearance::repaint();
}

fn start(w: &AppWindow, key: &'static str, title: &str) {
    let keys = if is_font(key) { vec![key] } else { crate::colors::KEYS.to_vec() };
    let before = keys.into_iter().map(|k| (k, prefs::value(k))).collect();
    ST.with(|s| *s.borrow_mut() = St { key, before, ..St::default() });
    let p = w.global::<Pick>();
    p.set_title(tr(title).into());
    p.set_fonts(is_font(key));
    p.set_own(match is_font(key) {
        true => prefs::value(key).is_some(),
        false => crate::colors::own(key == crate::colors::PRIMARY).is_some(),
    });
}

fn is_font(key: &str) -> bool {
    key == FONT || key == LYRICS_FONT
}

/// Obok okna, bo na Linuksie `fc-list` po zmianie czcionek odświeża ich spis nawet kilkanaście sekund.
pub fn with_fonts(then: impl FnOnce(Vec<String>) + 'static) {
    let task = zp::rt::spawn_blocking(zp::system_fonts);
    let _ = slint::spawn_local(async move {
        if let Ok(all) = task.await {
            then(all);
        }
    });
}

pub fn font(w: &AppWindow, key: &'static str, title: &str) {
    let weak = w.as_weak();
    let title = title.to_string();
    with_fonts(move |all| {
        if let Some(w) = weak.upgrade() {
            fonts(&w, key, &title, all);
        }
    });
}

fn fonts(w: &AppWindow, key: &'static str, title: &str, mut all: Vec<String>) {
    start(w, key, title);
    let now = crate::settings::font(key);
    if !all.iter().any(|f| f.eq_ignore_ascii_case(&now)) {
        all.insert(0, now);
    }
    // pusta nazwa to czcionka Zenitha
    all.retain(|f| !f.is_empty());
    all.insert(0, String::new());
    ST.with(|s| s.borrow_mut().all = all);
    let p = w.global::<Pick>();
    p.set_query(SharedString::new());
    filter(w);
    p.set_open(true);
}

fn filter(w: &AppWindow) {
    let p = w.global::<Pick>();
    let q = p.get_query().trim().to_lowercase();
    let now = crate::settings::font(ST.with(|s| s.borrow().key)).to_lowercase();
    let names = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.names = s.all.iter().filter(|f| q.is_empty() || f.to_lowercase().contains(&q)).cloned().collect();
        s.names.clone()
    });
    let cur = names.iter().position(|f| f.to_lowercase() == now);
    let rows: Vec<SharedString> = names.iter().map(Into::into).collect();
    p.set_names(ModelRc::new(VecModel::from(rows)));
    p.set_cur(cur.map_or(-1, |i| i as i32));
}

fn choose(w: &AppWindow, i: i32) {
    let Some(name) = ST.with(|s| s.borrow().names.get(i.max(0) as usize).cloned()) else {
        return;
    };
    put(ST.with(|s| s.borrow().key), Some(&name));
    let p = w.global::<Pick>();
    p.set_cur(i);
    p.set_own(!name.is_empty());
}

fn code(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue())
}

pub fn color_of(code: &str) -> Option<Color> {
    let n = u32::from_str_radix(code.strip_prefix('#')?, 16).ok()?;
    Some(Color::from_argb_encoded(0xff00_0000 | n))
}

fn recent() -> Vec<String> {
    let saved = prefs::value(RECENT).and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok());
    let mut all = saved.unwrap_or_default();
    all.retain(|c| color_of(c).is_some());
    all.truncate(RECENT_MAX);
    all
}

fn colors(all: impl Iterator<Item = Color>) -> ModelRc<Color> {
    ModelRc::new(VecModel::from(all.collect::<Vec<_>>()))
}

pub fn color(w: &AppWindow, key: &'static str, title: &str, now: Color) {
    start(w, key, title);
    let p = w.global::<Pick>();
    p.set_ready(colors(crate::appearance::ready_colors()));
    p.set_recent(colors(recent().iter().filter_map(|c| color_of(c))));
    p.invoke_load(now);
    show(w, now);
    p.set_open(true);
}

fn show(w: &AppWindow, c: Color) {
    let p = w.global::<Pick>();
    p.set_hex(code(c).to_uppercase().into());
    p.set_faint(faint(c));
}

fn faint(c: Color) -> bool {
    ST.with(|s| crate::appearance::faint(s.borrow().key == crate::colors::PRIMARY, c))
}

fn later(value: String) {
    LATER.with(|t| {
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(16), move || {
            put(ST.with(|s| s.borrow().key), Some(&value));
        });
    });
}

fn mixed(w: &AppWindow, c: Color) {
    show(w, c);
    w.global::<Pick>().set_own(true);
    later(code(c));
}

fn hex_typed(w: &AppWindow) {
    let p = w.global::<Pick>();
    let Some(c) = crate::colors::hex(&p.get_hex()).and_then(|h| color_of(&h)) else {
        return;
    };
    // pole zostaje takie, jak je wpisano, bo inaczej kursor skakałby na koniec
    p.invoke_load(c);
    p.set_faint(faint(c));
    p.set_own(true);
    later(code(c));
}

fn reset(w: &AppWindow) {
    LATER.with(slint::Timer::stop);
    let key = ST.with(|s| s.borrow().key);
    put(key, None);
    let p = w.global::<Pick>();
    p.set_own(false);
    if is_font(key) {
        p.set_query(SharedString::new());
        return filter(w);
    }
    if let Some(c) = color_of(&crate::appearance::default_color(key == crate::colors::PRIMARY)) {
        p.invoke_load(c);
        show(w, c);
    }
}

fn close(w: &AppWindow, keep: bool) {
    LATER.with(slint::Timer::stop);
    let St { key, before, .. } = ST.with(|s| s.take());
    let p = w.global::<Pick>();
    if !keep {
        before.iter().for_each(|(k, v)| save(k, v.as_deref()));
        crate::appearance::repaint();
    } else if !is_font(key) && p.get_own() {
        let hex = crate::colors::hex(&p.get_hex());
        // ostatni ruch myszy mógł jeszcze czekać na zegar
        if let Some(h) = hex {
            put(key, Some(&h));
            let mut all = recent();
            all.retain(|c| *c != h);
            all.insert(0, h);
            all.truncate(RECENT_MAX);
            prefs::put(RECENT, &serde_json::to_string(&all).unwrap_or_default());
        }
    }
    p.set_open(false);
    p.set_names(ModelRc::default());
    crate::settings::refresh();
}

pub fn install(w: &AppWindow) {
    let on = |f: fn(&AppWindow)| {
        let weak = w.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    let p = w.global::<Pick>();
    p.on_typed(on(filter));
    p.on_hex_typed(on(hex_typed));
    p.on_reset(on(reset));
    p.on_done(on(|w| close(w, true)));
    p.on_cancel(on(|w| close(w, false)));
    let weak = w.as_weak();
    p.on_choose(move |i| {
        if let Some(w) = weak.upgrade() {
            choose(&w, i);
        }
    });
    let weak = w.as_weak();
    p.on_mixed(move |c| {
        if let Some(w) = weak.upgrade() {
            mixed(&w, c);
        }
    });
}
