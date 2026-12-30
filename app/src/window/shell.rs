use crate::ui::{AppWindow, Find, Nav, Now, Pages, Pls, Tr};
use i_slint_core::window::WindowInner;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib::{self as zp, prefs};

const COLLAPSED_KEY: &str = "zenith_sidebar_collapsed";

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
    static SCROLL: RefCell<HashMap<String, f32>> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static PARKED: RefCell<Option<slint::SharedString>> = const { RefCell::new(None) };
}

pub fn at() -> String {
    HISTORY.with(|h| h.borrow().now.clone())
}

fn reopens(tab: &str) -> bool {
    let feed = ["explore", "for-you", "new-releases", "moods-genres", "mood", "more"];
    matches!(tab, "home" | "player") || feed.contains(&tab)
}

pub fn park() {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else { return };
    if w.window().is_visible() || parked() {
        return;
    }
    crate::views::home::rest(&w);
    crate::player::now_playing::rest(&w);
    let nav = w.global::<Nav>();
    let tab = nav.get_tab();
    if tab == "settings" {
        return;
    }
    SCROLL.with_borrow_mut(|s| s.insert(at(), w.global::<Pages>().get_y()));
    if reopens(&tab) {
        crate::views::explore::hide(&w);
    }
    PARKED.set(Some(tab));
    nav.set_tab("".into());
    crate::player::cinema_mode::restage(&w);
    w.global::<Now>().set_player_open(false);
    crate::lyrics::view::view_changed(&w);
    crate::audio::visualizer::refresh(&w);
    WindowInner::from_pub(w.window()).ensure_tree_instantiated();
}

pub fn parked() -> bool {
    PARKED.with_borrow(Option::is_some)
}

pub fn unpark() {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else { return };
    crate::player::now_playing::wake(&w);
    let Some(tab) = PARKED.with_borrow(Clone::clone) else { return };
    let y = SCROLL.with_borrow(|s| s.get(&at()).copied());
    w.global::<Pages>().set_want(y.unwrap_or(0.0));
    let theme = w.global::<crate::ui::Theme>();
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

fn show(w: &AppWindow, again: bool) {
    PARKED.set(None);
    let nav = w.global::<Nav>();
    HISTORY.with(|h| {
        let h = h.borrow();
        let (raw, arg) = h.now.split_once(':').unwrap_or((h.now.as_str(), ""));
        let (tab, cat) = match raw {
            "plugins" => ("settings", "plugins"),
            "favorites" | "downloads" => ("library", ""),
            t => (t, ""),
        };
        match tab {
            "search" => crate::views::search_results::open(w, arg),
            "browse" => crate::views::browse::open(w, arg),
            "collection" => crate::views::collection::open(w, arg),
            "settings" => crate::settings::open(w, raw, arg, again),
            "home" => crate::views::home::entered(w),
            "recap" => crate::views::recap::open(w),
            _ => {}
        }
        if matches!(
            tab,
            "explore" | "for-you" | "charts" | "new-releases" | "moods-genres" | "mood" | "more"
        ) {
            crate::views::explore::open(w, &h.now);
        } else {
            crate::views::explore::hide(w);
        }
        if tab != "recap" {
            crate::views::recap::hide(w);
        }
        if tab != "home" {
            crate::views::home::left(w);
        }
        nav.set_tab(tab.into());
        crate::player::cinema_mode::restage(w);
        if !crate::input::list_navigation::in_queue(w) {
            crate::input::list_navigation::forget(w);
        }
        let weak = w.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
            if let Some(w) = weak.upgrade() {
                crate::menus::popup_menu::hide_tip(&w);
            }
        });
        nav.set_settings_cat(cat.into());
        nav.set_in_favorites(h.now == "favorites");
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
        crate::lyrics::view::view_changed(w);
        crate::player::comments::ensure(w);
        crate::audio::visualizer::refresh(w);
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    w.set_own_frame(!cfg!(windows));
    #[cfg(target_os = "macos")]
    w.set_lights(crate::platform::macos::LIGHTS);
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
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        weak.upgrade().map(|w| crate::graphics::page_transition::moves(&w));
    });
    let weak = w.as_weak();
    nav.on_go(move |what| {
        let Some(w) = weak.upgrade() else { return };
        let nav = w.global::<Nav>();
        if what == "toggle-sidebar" {
            let (on, was) = (!nav.get_collapsed(), w.get_sidebar_w());
            nav.set_collapsed(on);
            crate::graphics::page_transition::sidebar(&w, was);
            let v = if on { "1" } else { "0" };
            prefs::put_later(COLLAPSED_KEY, v);
            return;
        }
        let (pages, from) = (w.global::<Pages>(), at());
        SCROLL.with_borrow_mut(|s| {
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
            crate::graphics::page_transition::page(&w, &from, &to, what == "back");
            crate::graphics::cover_animation::leave(&w, &from, &to);
        }
        show(&w, matches!(what.as_str(), "back" | "forward"));
    });
    show(w, false);
    let find = w.global::<Find>();
    find.set_can_recognize(!cfg!(target_os = "macos"));
    find.on_recognize(|| zp::tray_action("recognize"));
}

static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn restart() {
    RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
    quit();
}

pub fn quit() {
    zp::stop_engine();
    let _ = slint::quit_event_loop();
}

pub fn restarting() -> bool {
    RESTART.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn on_event(w: &AppWindow, event: &str, payload: &serde_json::Value) -> bool {
    match event {
        "zenith-recognize" => {
            let state: serde_json::Value = payload
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            crate::views::search_suggestions::recognized(w, &state);
            true
        }
        "local-scan" => {
            crate::settings::on_scan(payload);
            true
        }
        zp::DB_CHANGED => {
            crate::notifications::engine_notices::database(zp::db_notice());
            crate::library::refresh_shelf();
            true
        }
        "zenith-tray-action"
            if matches!(
                payload.as_str(),
                Some("like" | "dislike" | "toggle-shuffle" | "cycle-loop")
            ) =>
        {
            crate::input::shortcuts::run(w, payload.as_str().unwrap_or(""));
            true
        }
        "zenith-tray-action" if payload == "show-window" => {
            crate::window::tray::toggle(w);
            true
        }
        "zenith-tray-action" if payload.as_str().is_some_and(|a| a.starts_with("rate:")) => {
            let rate = payload.as_str().and_then(|a| a[5..].parse().ok());
            rate.into_iter().for_each(|r| crate::audio::effects::set_rate(w, r));
            true
        }
        "zenith-open-files" => {
            let paths = payload.as_str().and_then(|s| serde_json::from_str(s).ok());
            crate::input::drag_and_drop::open(paths.unwrap_or_default());
            true
        }
        "uploads" => {
            crate::library::uploads::on_event(w, payload);
            true
        }
        "zenith-play" => {
            crate::library::play_counts::changed(payload);
            true
        }
        "download-progress" => {
            crate::library::downloads::on_progress(payload);
            true
        }
        "zaudio-output" => {
            crate::notifications::toast::push(&crate::audio::sound_settings::exclusive_note(payload), crate::notifications::toast::Tone::Info);
            true
        }
        "zaudio-device" => {
            crate::audio::equalizer::output_changed(payload.as_str().unwrap_or(""));
            true
        }
        "zaudio-swapped" => {
            crate::audio::sound_settings::swapped(payload);
            true
        }
        "zenith-karaoke" => {
            match payload["kind"].as_str() {
                Some(k) if k.starts_with("parts-") => crate::audio::practice_mode::on_event(payload),
                _ => crate::audio::vocal_separation::on_event(payload),
            }
            true
        }
        "zenith-vst" | "zenith-discord-voice" => {
            crate::settings::refresh();
            true
        }
        "zenith-library" => {
            crate::library::favorites::synced(serde_json::from_value(payload.clone()).unwrap_or_default());
            true
        }
        "zenith-relay" => {
            let t = zp::i18n::current();
            let device = payload["device"].as_str().unwrap_or("");
            match payload["kind"].as_str().unwrap_or("") {
                "sent" => crate::notifications::toast::push(&t.get("handoffSent").replace("{device}", device), crate::notifications::toast::Tone::Success),
                "noanswer" => {
                    crate::notifications::toast::push(&t.get("handoffNoAnswer").replace("{device}", device), crate::notifications::toast::Tone::Error)
                }
                "clock" => {
                    let min = payload["minutes"].as_i64().unwrap_or(0).abs().to_string();
                    crate::notifications::toast::push(&t.get("relayClockOff").replace("{min}", &min), crate::notifications::toast::Tone::Error)
                }
                "peers" => {
                    crate::integrations::cast::switched(w);
                    crate::settings::refresh();
                }
                _ => {}
            }
            true
        }
        "zenith-track" => {
            crate::player::player_bar::poke();
            true
        }
        "zenith-queue-cut" => {
            let n = crate::locale::icu::grouped(payload.as_u64().unwrap_or(0), &zp::innertube::native_lang());
            let text = zp::i18n::current().get("queueCut").replace("{n}", &n);
            crate::notifications::toast::push(&text, crate::notifications::toast::Tone::Info);
            true
        }
        "zenith-youtube-paused" => {
            crate::notifications::engine_notices::youtube_paused();
            true
        }
        "zenith-stream-failed" => {
            crate::notifications::engine_notices::stream_failed(w, payload);
            true
        }
        "zenith-deeplink" => {
            crate::notifications::engine_notices::link(payload.as_str().unwrap_or(""));
            true
        }
        "zenith-release" => {
            crate::notifications::engine_notices::release(w, payload.as_str().unwrap_or(""));
            true
        }
        "zenith-cast-failed" => {
            crate::integrations::cast::load_failed(payload.as_str().unwrap_or(""));
            true
        }
        "zenith-releases" => {
            crate::views::explore::releases_changed();
            crate::notifications::bell_panel::releases();
            true
        }
        "zenith-together" => {
            crate::integrations::listen_together::on_event(payload);
            true
        }
        "zenith-api-cmd" => {
            crate::integrations::phone_remote::command(w, payload);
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
