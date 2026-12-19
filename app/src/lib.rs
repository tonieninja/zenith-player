pub mod ago;
pub mod app_icon;
pub mod appearance;
pub mod blur;
pub mod brand;
pub mod browse;
#[cfg(windows)]
pub mod chrome;
pub mod collection;
pub mod comments;
pub mod covers;
pub mod effects;
pub mod engine;
pub mod episode;
pub mod eq;
pub mod explore;
pub mod favorites;
pub mod home;
pub mod hotkeys;
pub mod icu;
pub mod karaoke;
pub mod layers;
pub mod library;
#[cfg(windows)]
pub mod lyrics;
pub mod lyricsview;
pub mod menu;
pub mod own;
pub mod paint;
pub mod play;
pub mod player;
pub mod playerview;
pub mod plugin_opts;
pub mod queue;
pub mod results;
pub mod settings;
pub mod shell;
pub mod shot;
pub mod sidebar;
pub mod skin;
pub mod sound;
pub mod suggest;
pub mod theme;
pub mod toast;
pub mod tray;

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
