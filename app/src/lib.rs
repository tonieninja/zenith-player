pub mod ago;
pub mod account;
pub mod app_icon;
pub mod appearance;
pub mod blocklist;
pub mod blur;
pub mod brand;
pub mod browse;
#[cfg(windows)]
pub mod chrome;
pub mod collection;
pub mod colors;
pub mod comments;
pub mod covers;
pub mod downloads;
pub mod form;

// shortcut: Odkrywaj i strona wykonawcy filtrują dopiero przy wczytaniu; dojdą, gdy będą trzymać surowe sekcje
/// filtersChanged: otwarte listy od razu bez ukrytych i zablokowanych.
pub fn filters_changed() {
    collection::refilter();
    results::refilter();
    home::refilter();
    library::refilter();
}
pub mod effects;
pub mod engine;
pub mod episode;
pub mod eq;
pub mod explore;
pub mod favorites;
pub mod history;
pub mod home;
pub mod hotkeys;
pub mod icu;
pub mod karaoke;
pub mod keys;
pub mod layers;
pub mod library;
pub mod licenses;
pub mod linux_notes;
#[cfg(windows)]
pub mod lyrics;
pub mod lyricsrc;
pub mod lyricsview;
pub mod logs;
pub mod marks;
pub mod menu;
pub mod onboarding;
pub mod playlists;
pub mod cast;
pub mod cinema;
pub mod mini;
pub mod mono;
pub mod net;
pub mod nerd;
pub mod trackmenu;
pub mod overlay;
pub mod transfer;
pub mod user_plugins;
pub mod video;
pub mod own;
pub mod paint;
pub mod play;
pub mod player;
pub mod playerview;
pub mod plugin_opts;
pub mod queue;
pub mod remote;
pub mod results;
pub mod room;
pub mod scrobblers;
pub mod settings;
pub mod shell;
pub mod shot;
pub mod sidebar;
pub mod skin;
pub mod sound;
pub mod suggest;
pub mod taste;
pub mod theme;
pub mod toast;
pub mod topbar;
pub mod tray;
pub mod update;
pub mod vocals;

/// Obrazy składane w Ruście (logo, poświaty) dla bieżącej skali ekranu.
pub fn rescale(w: &ui::AppWindow) {
    brand::render(w);
    player::set_glows(w);
    home::rescale(w);
    explore::rescale(w);
}

pub mod ui {
    slint::include_modules!();
}
