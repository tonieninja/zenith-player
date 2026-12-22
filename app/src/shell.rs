// Teksty i nawigacja powłoki: activeTab z historią Wstecz/Dalej jak useHistoryNav.
use crate::ui::{AppWindow, Find, Nav, Now, Tr};
use slint::ComponentHandle;
use std::cell::RefCell;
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
        // inna zakładka Biblioteki nie dokłada wpisu (sameMain w navigateTo), otwarta z niej lista już tak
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

fn is_library(entry: &str) -> bool {
    matches!(entry, "library" | "favorites" | "downloads") || entry.starts_with("library:")
}

thread_local! {
    static HISTORY: RefCell<History> = RefCell::new(History::new("home"));
}

fn show(w: &AppWindow) {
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
            "settings" => crate::settings::open(w, raw, arg),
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
        nav.set_tab(tab.into());
        nav.set_settings_cat(cat.into());
        nav.set_in_favorites(h.now == "favorites");
        if tab == "library" {
            crate::library::open(w, &h.now);
        } else {
            crate::library::hide();
        }
        nav.set_can_back(h.can_back());
        nav.set_forward_depth(h.forward_depth() as i32);
        w.global::<Now>().set_player_open(tab == "player");
        crate::lyricsview::view_changed(w);
    });
}

pub fn install(w: &AppWindow) {
    w.global::<Tr>()
        .on_get(|key, _rev| zp::i18n::current().get(&key).into());
    let nav = w.global::<Nav>();
    nav.set_collapsed(prefs::value(COLLAPSED_KEY).as_deref() == Some("1"));
    let weak = w.as_weak();
    nav.on_go(move |what| {
        let Some(w) = weak.upgrade() else { return };
        let nav = w.global::<Nav>();
        match what.as_str() {
            "toggle-sidebar" => {
                let on = !nav.get_collapsed();
                nav.set_collapsed(on);
                let v = if on { "1" } else { "0" };
                zp::rt::spawn_blocking(move || prefs::put(COLLAPSED_KEY, v));
                return;
            }
            "back" => HISTORY.with(|h| h.borrow_mut().back()),
            "forward" => HISTORY.with(|h| h.borrow_mut().forward()),
            tab => HISTORY.with(|h| h.borrow_mut().open(tab)),
        }
        show(&w);
    });
    show(w);
    let find = w.global::<Find>();
    find.set_can_recognize(!cfg!(target_os = "macos"));
    find.on_recognize(|| zp::tray_action("recognize"));
}

static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Restart jak `request_restart` w Tauri: zapis stanu, koniec pętli, nowy proces startuje w `main`.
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
        // ładunek to tekst JSON {"on": bool, "found"?, "error"?} jak dla okna JS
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
        // ładunek to tekst JSON z listą ścieżek: drugie uruchomienie, „Otwórz za pomocą”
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
        "zenith-karaoke" => {
            crate::vocals::on_event(payload);
            true
        }
        // useRelayCommands: Play Anywhere zgłasza wysłanie, brak odpowiedzi i rozjechany zegar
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
                "peers" => crate::settings::refresh(),
                _ => {}
            }
            true
        }
        // następny utwór wybrany przez silnik albo kliknięty: pasek i okładka od razu, bez czekania na zegar
        "zenith-track" => {
            crate::player::poke();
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
