pub mod desktop_overlay;
pub mod editor;
pub mod karaoke;
#[cfg(windows)]
pub mod line_fill;
pub mod line_layout;
#[cfg(any(not(windows), feature = "soft-rail"))]
#[path = "scroller_slint.rs"]
pub mod scroller;
#[cfg(all(windows, not(feature = "soft-rail")))]
#[path = "scroller_windows.rs"]
pub mod scroller;
pub mod sources;
pub mod view;
