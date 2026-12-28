// teksty i nawigacja powłoki z historią Wstecz/Dalej.
use crate::ui::{AppWindow, Find, Nav, Now, Pages, Pls, Tr};
use i_slint_core::window::WindowInner;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib::{self as zp, prefs};

const COLLAPSED_KEY: &str = "zenith_sidebar_collapsed";

/// Historia widoków: wstecz zdejmuje ostatni, dalej wraca do zdjętego, nowy widok czyści drogę naprzód.
#[derive(Default, Debug, PartialEq)]
pub struct History {
    pub now: String,
    back: Vec<String>,
    forward: Vec<String>,
}

impl History {
    pub fn new(start: &str) -> Self {
        Self {
            now: start.into(),
            ..Self::default()
        }
    }

    pub fn open(&mut self, tab: &str) {
        // inna zakładka Biblioteki nie dokłada wpisu, otwarta z niej lista już tak
        if is_library(&self.now) && is_library(tab) && !tab.starts_with("library:collections:") {
            self.now = tab.into();
            return;
        }
        if self.now != tab {
            self.back.push(std::mem::replace(&mut self.now, tab.into()));
            self.forward.clear();
        }
    }

    pub fn back(&mut self) {
        if let Some(prev) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.now, prev));
        }
    }

    pub fn forward(&mut self) {
        if let Some(next) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.now, next));
        }
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn forward_depth(&self) -> usize {
        self.forward.len()
    }
}

pub(crate) fn is_library(entry: &str) -> bool {
    matches!(entry, "library" | "favorites" | "downloads") || entry.starts_with("library:")
}

thread_local! {
    static HISTORY: RefCell<History> = RefCell::new(History::new("home"));
    // przewinięcie stron, na które można wrócić, w px logicznych
    static SCROLL: RefCell<HashMap<String, f32>> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    // stronę zdjęto na czas pobytu w zasobniku
    static PARKED: RefCell<Option<slint::SharedString>> = const { RefCell::new(None) };
}

/// Otwarta strona jako wpis historii, np. „collection:VL…”.
pub fn at() -> String {
    HISTORY.with(|h| h.borrow().now.clone())
}

/// Strona, która po ponownym otwarciu wygląda tak samo; w pozostałych zginąłby filtr, okres albo kraj.
fn reopens(tab: &str) -> bool {
    let feed = ["explore", "for-you", "new-releases", "moods-genres", "mood", "more"];
    matches!(tab, "home" | "player") || feed.contains(&tab)
}

/// Okno zostaje w zasobniku: strona znika z drzewa razem z okładkami, czyli z kilkoma MB.
pub fn park() {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else { return };
    if w.window().is_visible() || parked() {
        return;
    }
    crate::home::rest(&w);
    crate::playerview::rest(&w);
    let nav = w.global::<Nav>();
    let tab = nav.get_tab();
    // wpisany, a niezapisany tekst w Ustawieniach żyje tylko na stronie
    if tab == "settings" {
        return;
    }
    SCROLL.with_borrow_mut(|s| s.insert(at(), w.global::<Pages>().get_y()));
    if reopens(&tab) {
        crate::explore::hide(&w);
    }
    PARKED.set(Some(tab));
    nav.set_tab("".into());
    crate::cinema::restage(&w);
    w.global::<Now>().set_player_open(false);
    crate::lyricsview::view_changed(&w);
    crate::visualizer::refresh(&w);
    // schowane okno się nie rysuje, więc samo nie zdjęłoby strony z drzewa
    WindowInner::from_pub(w.window()).ensure_tree_instantiated();
}

pub fn parked() -> bool {
    PARKED.with_borrow(Option::is_some)
}

/// Przed pokazaniem okna: ta sama strona w tym samym miejscu.
pub fn unpark() {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else { return };
    crate::playerview::wake(&w);
    let Some(tab) = PARKED.with_borrow(Clone::clone) else { return };
    let y = SCROLL.with_borrow(|s| s.get(&at()).copied());
    w.global::<Pages>().set_want(y.unwrap_or(0.0));
    let theme = w.global::<crate::ui::Theme>();
    // wracająca strona stoi od razu, bez animacji wejścia
    theme.set_entering(true);
    if reopens(&tab) {
        show(&w, false);
    } else {
        PARKED.set(None);
        w.global::<Nav>().set_tab(tab);
    }
    WindowInner::from_pub(w.window()).ensure_tree_instantiated();
    theme.set_entering(false);
}

/// `again`: powrót „Wstecz” albo „Dalej”, więc strona ma wyglądać tak, jak ją zostawiono.
fn show(w: &AppWindow, again: bool) {
    PARKED.set(None);
    let nav = w.global::<Nav>();
    HISTORY.with(|h| {
        let h = h.borrow();
        // wpis z parametrem ma postać „karta:parametr”, np. search:zapytanie
        let (raw, arg) = h.now.split_once(':').unwrap_or((h.now.as_str(), ""));
        let (tab, cat) = match raw {
            "plugins" => ("settings", "plugins"),
            "favorites" | "downloads" => ("library", ""),
            t => (t, ""),
        };
        match tab {
            "search" => crate::results::open(w, arg),
            "browse" => crate::browse::open(w, arg),
            "collection" => crate::collection::open(w, arg),
            "settings" => crate::settings::open(w, raw, arg, again),
            "home" => crate::home::entered(w),
            "recap" => crate::recap::open(w),
            _ => {}
        }
        if matches!(
            tab,
            "explore" | "for-you" | "charts" | "new-releases" | "moods-genres" | "mood" | "more"
        ) {
            crate::explore::open(w, &h.now);
        } else {
            crate::explore::hide(w);
        }
        if tab != "recap" {
            crate::recap::hide(w);
        }
        if tab != "home" {
            crate::home::left(w);
        }
        nav.set_tab(tab.into());
        crate::cinema::restage(w);
        if !crate::rows::in_queue(w) {
            crate::rows::forget(w);
        }
        // kliknięty przycisk mógł zniknąć razem ze stroną, a jego dymek dopiero się pokaże
        let weak = w.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
            if let Some(w) = weak.upgrade() {
                crate::menu::hide_tip(&w);
            }
        });
        nav.set_settings_cat(cat.into());
        nav.set_in_favorites(h.now == "favorites");
        // Biblioteka zaznacza własne listy sama
        if tab != "library" {
            let id = if matches!(tab, "collection" | "browse") { arg } else { "" };
            w.global::<Pls>().set_open_id(id.into());
        }
        if tab == "library" {
            crate::library::open(w, &h.now);
        } else {
            crate::library::hide();
        }
        nav.set_can_back(h.can_back());
        nav.set_forward_depth(h.forward_depth() as i32);
        w.global::<Now>().set_player_open(tab == "player");
        crate::lyricsview::view_changed(w);
        crate::comments::ensure(w);
        crate::visualizer::refresh(w);
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    w.set_own_frame(!cfg!(windows));
    #[cfg(target_os = "macos")]
    w.set_lights(crate::mac::LIGHTS);
    // macOS sam zmienia rozmiar okna za krawędź
    w.set_edge(if cfg!(target_os = "linux") { 5.0 } else { 0.0 });
    let weak = w.as_weak();
    w.on_minimize({
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                w.window().set_minimized(true);
            }
        }
    });
    w.on_toggle_maximize(move || {
        if let Some(w) = weak.upgrade() {
            let max = w.window().is_maximized();
            w.window().set_maximized(!max);
        }
    });
    w.global::<Tr>()
        .on_get(|key, _rev| zp::i18n::current().get(&key).into());
    w.global::<Tr>().on_upper(|text, _rev| zp::i18n::upper(&text).into());
    let nav = w.global::<Nav>();
    nav.set_collapsed(prefs::value(COLLAPSED_KEY).as_deref() == Some("1"));
    let weak = w.as_weak();
    // kontekst Slinta powstaje dopiero z pętlą zdarzeń
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        weak.upgrade().map(|w| crate::veil::moves(&w));
    });
    let weak = w.as_weak();
    nav.on_go(move |what| {
        let Some(w) = weak.upgrade() else { return };
        let nav = w.global::<Nav>();
        if what == "toggle-sidebar" {
            let (on, was) = (!nav.get_collapsed(), w.get_sidebar_w());
            nav.set_collapsed(on);
            crate::veil::sidebar(&w, was);
            let v = if on { "1" } else { "0" };
            prefs::put_later(COLLAPSED_KEY, v);
            return;
        }
        let (pages, from) = (w.global::<Pages>(), at());
        SCROLL.with_borrow_mut(|s| {
            // bardzo długa sesja nie zbiera miejsc na stronach bez końca
            if s.len() > 200 {
                s.clear();
            }
            s.insert(from.clone(), pages.get_y());
        });
        let want = match what.as_str() {
            "back" | "forward" => {
                HISTORY.with_borrow_mut(|h| if what == "back" { h.back() } else { h.forward() });
                SCROLL.with_borrow(|s| s.get(&at()).copied())
            }
            tab => {
                HISTORY.with_borrow_mut(|h| h.open(tab));
                None
            }
        };
        if let Some(view) = at().strip_prefix("library:collections:") {
            crate::library::ahead(view);
        }
        pages.set_want(want.unwrap_or(0.0));
        if at() == from {
            pages.set_top_rev(pages.get_top_rev() + 1);
        }
        let to = at();
        if from != to {
            crate::veil::page(&w, &from, &to, what == "back");
            crate::flight::leave(&w, &from, &to);
        }
        show(&w, matches!(what.as_str(), "back" | "forward"));
    });
    show(w, false);
    let find = w.global::<Find>();
    find.set_can_recognize(!cfg!(target_os = "macos"));
    find.on_recognize(|| zp::tray_action("recognize"));
}

static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Restart: zapis stanu, koniec pętli, nowy proces startuje w `main`.
pub fn restart() {
    RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
    quit();
}

/// Koniec programu; pobraną aktualizację podmienia już `main` po wyjściu z pętli.
pub fn quit() {
    zp::stop_engine();
    let _ = slint::quit_event_loop();
}

pub fn restarting() -> bool {
    RESTART.load(std::sync::atomic::Ordering::Relaxed)
}

/// Zdarzenia silnika dla powłoki; zwraca true, gdy zdarzenie było jej.
pub fn on_event(w: &AppWindow, event: &str, payload: &serde_json::Value) -> bool {
    match event {
        // ładunek to tekst JSON {"on": bool, "found"?, "error"?}
        "zenith-recognize" => {
            let state: serde_json::Value = payload
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            crate::suggest::recognized(w, &state);
            true
        }
        "local-scan" => {
            crate::settings::on_scan(payload);
            true
        }
        zp::DB_CHANGED => {
            crate::notices::database(zp::db_notice());
            crate::library::refresh_shelf();
            true
        }
        // akcje, których silnik nie zna: skróty globalne, zasobnik i pilot
        "zenith-tray-action"
            if matches!(
                payload.as_str(),
                Some("like" | "dislike" | "toggle-shuffle" | "cycle-loop")
            ) =>
        {
            crate::keys::run(w, payload.as_str().unwrap_or(""));
            true
        }
        "zenith-tray-action" if payload == "show-window" => {
            crate::tray::toggle(w);
            true
        }
        // prędkość z panelu multimediów systemu (SMTC, MPRIS)
        "zenith-tray-action" if payload.as_str().is_some_and(|a| a.starts_with("rate:")) => {
            let rate = payload.as_str().and_then(|a| a[5..].parse().ok());
            rate.into_iter().for_each(|r| crate::effects::set_rate(w, r));
            true
        }
        // ładunek to tekst JSON {"on": bool, "found"?, "error"?}
        "zenith-open-files" => {
            let paths = payload.as_str().and_then(|s| serde_json::from_str(s).ok());
            crate::dropped::open(paths.unwrap_or_default());
            true
        }
        "uploads" => {
            crate::uploads::on_event(w, payload);
            true
        }
        // odsłuch zapisany w historii: liczniki „12×” na widocznych listach rosną od razu
        "zenith-play" => {
            crate::own::changed(payload);
            true
        }
        "download-progress" => {
            crate::downloads::on_progress(payload);
            true
        }
        "zaudio-output" => {
            crate::toast::push(&crate::sound::exclusive_note(payload), crate::toast::Tone::Info);
            true
        }
        "zaudio-device" => {
            crate::eq::output_changed(payload.as_str().unwrap_or(""));
            true
        }
        // skrót „przełącz wyjście” działa też przy schowanym oknie, więc przełącza silnik, a okno tylko mówi, co wyszło
        "zaudio-swapped" => {
            crate::sound::swapped(payload);
            true
        }
        "zenith-karaoke" => {
            match payload["kind"].as_str() {
                Some(k) if k.starts_with("parts-") => crate::practice::on_event(payload),
                _ => crate::vocals::on_event(payload),
            }
            true
        }
        "zenith-vst" | "zenith-discord-voice" => {
            crate::settings::refresh();
            true
        }
        // zmiany z drugiego komputera: ulubione i odcinki trzyma okno, reszta jest już w bazie
        "zenith-library" => {
            crate::favorites::synced(serde_json::from_value(payload.clone()).unwrap_or_default());
            true
        }
        // Play Anywhere zgłasza wysłanie, brak odpowiedzi i rozjechany zegar
        "zenith-relay" => {
            let t = zp::i18n::current();
            let device = payload["device"].as_str().unwrap_or("");
            match payload["kind"].as_str().unwrap_or("") {
                "sent" => crate::toast::push(&t.get("handoffSent").replace("{device}", device), crate::toast::Tone::Success),
                "noanswer" => {
                    crate::toast::push(&t.get("handoffNoAnswer").replace("{device}", device), crate::toast::Tone::Error)
                }
                "clock" => {
                    let min = payload["minutes"].as_i64().unwrap_or(0).abs().to_string();
                    crate::toast::push(&t.get("relayClockOff").replace("{min}", &min), crate::toast::Tone::Error)
                }
                "peers" => {
                    crate::cast::switched(w);
                    crate::settings::refresh();
                }
                _ => {}
            }
            true
        }
        // następny utwór wybrany przez silnik albo kliknięty: pasek i okładka od razu, bez czekania na zegar
        "zenith-track" => {
            crate::player::poke();
            true
        }
        "zenith-queue-cut" => {
            let n = crate::icu::grouped(payload.as_u64().unwrap_or(0), &zp::innertube::native_lang());
            let text = zp::i18n::current().get("queueCut").replace("{n}", &n);
            crate::toast::push(&text, crate::toast::Tone::Info);
            true
        }
        "zenith-youtube-paused" => {
            crate::notices::youtube_paused();
            true
        }
        "zenith-stream-failed" => {
            crate::notices::stream_failed(w, payload);
            true
        }
        "zenith-deeplink" => {
            crate::notices::link(payload.as_str().unwrap_or(""));
            true
        }
        "zenith-release" => {
            crate::notices::release(w, payload.as_str().unwrap_or(""));
            true
        }
        "zenith-cast-failed" => {
            crate::cast::load_failed(payload.as_str().unwrap_or(""));
            true
        }
        "zenith-releases" => {
            crate::explore::releases_changed();
            crate::bell::releases();
            true
        }
        "zenith-together" => {
            crate::room::on_event(payload);
            true
        }
        // komendy pilota, których silnik nie wykona sam
        "zenith-api-cmd" => {
            crate::remote::command(w, payload);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_walk_the_visited_views() {
        let mut h = History::new("home");
        h.open("explore");
        h.open("library");
        h.back();
        assert_eq!(h.now, "explore");
        assert_eq!(h.forward_depth(), 1);
        h.forward();
        assert_eq!(h.now, "library");
        h.back();
        h.open("settings");
        // nowy widok po cofnięciu kasuje drogę naprzód
        assert_eq!(h.forward_depth(), 0);
        h.open("settings");
        assert_eq!(h.back.len(), 2);
    }

    #[test]
    fn library_tabs_replace_the_entry_and_lists_push() {
        let mut h = History::new("home");
        h.open("library");
        h.open("library:albums");
        h.open("favorites");
        assert_eq!((h.now.as_str(), h.back.len()), ("favorites", 1));
        h.open("library:collections:lib:3");
        h.back();
        assert_eq!(h.now, "favorites");
    }
}
