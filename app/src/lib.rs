pub mod blur;
pub mod brand;
#[cfg(windows)]
pub mod chrome;
pub mod engine;
pub mod hotkeys;
pub mod layers;
#[cfg(windows)]
pub mod lyrics;
pub mod player;
pub mod shell;
pub mod shot;
pub mod theme;
pub mod tray;

pub fn rescale(w: &ui::AppWindow) {
    brand::render(w);
    player::set_glows(w);
}

pub mod ui {
    slint::include_modules!();
}
