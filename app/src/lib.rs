pub mod account;
pub mod appearance;
pub mod audio;
pub mod diagnostics;
pub mod dialogs;
pub mod engine;
pub mod graphics;
pub mod input;
pub mod integrations;
pub mod library;
pub mod locale;
pub mod lyrics;
pub mod menus;
pub mod notifications;
pub mod platform;
pub mod player;
pub mod settings;
pub mod video;
pub mod views;
pub mod window;

pub use zenith_ui as ui;

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

pub fn filters_changed() {
    views::collection::refilter();
    views::search_results::refilter();
    views::home::refilter();
    views::explore::refilter();
    views::browse::refilter();
    library::refilter();
}

pub fn rescale(w: &ui::AppWindow) {
    appearance::logo::render(w);
    player::player_bar::set_glows(w);
    views::home::rescale(w);
    views::explore::rescale(w);
    appearance::glass::refresh(w);
}
