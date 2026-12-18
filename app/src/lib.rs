pub mod blur;
pub mod engine;
pub mod layers;
#[cfg(windows)]
pub mod lyrics;
pub mod shot;
pub mod theme;

pub mod ui {
    slint::include_modules!();
}
