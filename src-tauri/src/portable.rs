use std::path::{Path, PathBuf};

use crate::updater::{kind, Kind};

/// Goły exe, także ten, którego pilnuje Scoop.
pub fn is_portable() -> bool {
    crate::updater::is_portable() || managed()
}

pub fn cleanup_old_exe() {
    if !is_portable() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(with_suffix(&exe, "old"));
    }
}

pub(crate) fn managed() -> bool {
    cfg!(windows) && !cfg!(debug_assertions) && kind() == Kind::Managed
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".");
    s.push(suffix);
    PathBuf::from(s)
}
