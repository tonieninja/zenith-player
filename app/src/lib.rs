pub mod blur;
#[cfg(windows)]
pub mod chrome;
pub mod engine;
pub mod hotkeys;
pub mod layers;
#[cfg(windows)]
pub mod lyrics;
pub mod player;
pub mod shot;
pub mod theme;
pub mod tray;

pub mod ui {
    slint::include_modules!();
}
