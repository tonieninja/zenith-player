#[cfg(target_os = "macos")]
pub mod macos;
pub mod network_status;
pub mod process_startup;
#[cfg(windows)]
pub mod taskbar;
