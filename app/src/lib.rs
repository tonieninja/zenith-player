pub mod ago;
pub mod account;
pub mod app_icon;
pub mod appearance;
pub mod artist_radio;
pub mod aside;
pub mod autodl;
pub mod bell;
pub mod blocklist;
pub mod blur;
pub mod brand;
pub mod browse;
#[cfg(windows)]
pub mod chrome;
pub mod collate;
pub mod collection;
pub mod colors;
pub mod comments;
pub mod covers;
pub mod downloads;
pub mod dropped;
pub mod fileformat;
pub mod form;
#[cfg(windows)]
pub mod frames;
pub mod flight;

/// Otwarte listy od razu bez ukrytych i zablokowanych.
pub fn filters_changed() {
    collection::refilter();
    results::refilter();
    home::refilter();
    explore::refilter();
    browse::refilter();
    library::refilter();
}
pub mod after;
pub mod effects;
pub mod engine;
pub mod episode;
pub mod eq;
pub mod explore;
pub mod favorites;
pub mod harden;
pub mod history;
pub mod dvoice;
pub mod homeserver;
pub mod home;
pub mod hotkeys;
pub mod icu;
pub mod karaoke;
pub mod keys;
pub mod layers;
pub mod library;
pub mod licenses;
pub mod linux_notes;
pub mod listdlg;
pub mod longpress;
#[cfg(all(windows, not(feature = "soft-rail")))]
pub mod lyrics;
#[cfg(any(not(windows), feature = "soft-rail"))]
#[path = "softrail.rs"]
pub mod lyrics;
pub mod lyricsheet;
pub mod lyricsrc;
pub mod lyricsview;
pub mod logs;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod marks;
pub mod menu;
pub mod notices;
pub mod onboarding;
pub mod playlists;
pub mod cast;
pub mod cinema;
pub mod mini;
pub mod mono;
pub mod net;
pub mod nerd;
pub mod trackmenu;
pub mod cardmenu;
pub mod overlay;
pub mod transfer;
pub mod user_plugins;
pub mod veil;
pub mod video;
// na Windows tylko testy dekodera, bo obraz idzie tam przez Media Foundation
#[cfg(any(not(windows), test))]
#[cfg_attr(windows, allow(dead_code))]
mod video_soft;
pub mod own;
pub mod paint;
pub mod pane;
pub mod place;
pub mod pick;
pub mod pickmenu;
pub mod rows;
pub mod picks;
pub mod play;
pub mod phonecast;
pub mod player;
pub mod playerview;
pub mod plugin_opts;
pub mod potoken;
pub mod practice;
pub mod preview;
pub mod queue;
pub mod quick;
pub mod radio;
pub mod recap;
pub mod recent;
pub mod recs;
pub mod remote;
pub mod results;
pub mod room;
pub mod scrobblers;
pub mod settings;
pub mod rhythm;
pub mod sharecard;
pub mod shell;
pub mod shot;
pub mod sidebar;
pub mod signin;
pub mod skin;
pub mod smart;
pub mod resume;
pub mod sorts;
pub mod sound;
pub mod spotify;
pub mod spotify_play;
pub mod stretch;
pub mod studio;
pub mod suggest;
#[cfg(windows)]
pub mod sweep;
pub mod taste;
#[cfg(windows)]
pub mod taskbar;
pub mod theme;
pub mod toast;
pub mod topbar;
pub mod tray;
pub mod update;
pub mod uploads;
pub mod visualizer;
pub mod vocals;
pub mod vst;
pub mod wave;

/// Obrazy składane w Ruście (logo, poświaty) dla bieżącej skali ekranu.
pub fn rescale(w: &ui::AppWindow) {
    brand::render(w);
    player::set_glows(w);
    home::rescale(w);
    explore::rescale(w);
    pane::refresh(w);
}

pub use zenith_ui as ui;
