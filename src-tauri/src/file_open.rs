use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Eksplorator otwiera każdy zaznaczony plik osobnym procesem, więc ścieżki bez przerwy 0,3 s idą jedną paczką
const QUIET: Duration = Duration::from_millis(300);
static PENDING: Mutex<Option<(Vec<String>, Instant)>> = Mutex::new(None);

/// Istniejące pliki i foldery z wiersza poleceń, także adresy file:// z menedżerów plików Linuksa.
pub fn from_args<S: AsRef<str>>(args: &[S], cwd: &Path) -> Vec<String> {
    args.iter()
        .skip(1)
        .map(AsRef::as_ref)
        .filter(|a| !a.starts_with('-') && (!a.contains("://") || a.starts_with("file://")))
        .map(|a| crate::m3u::file_path(a, cwd))
        .filter(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Pliki otwarte w macOS przez Findera albo „Otwórz za pomocą”.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn from_urls(urls: &[tauri::Url]) -> Vec<String> {
    urls.iter()
        .filter_map(|u| u.to_file_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

pub fn deliver(app: &tauri::AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((list, at)) = pending.as_mut() {
        list.extend(paths);
        *at = Instant::now();
        return;
    }
    *pending = Some((paths, Instant::now()));
    drop(pending);
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(QUIET);
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if pending.as_ref().is_some_and(|(_, at)| at.elapsed() < QUIET) {
            continue;
        }
        let Some((paths, _)) = pending.take() else {
            return;
        };
        drop(pending);
        let json = serde_json::to_string(&paths).unwrap_or_default();
        if !crate::windows::defer_ui_event("zenith-open-files", &json) {
            use tauri::Emitter;
            let _ = app.emit_to("main", "zenith-open-files", json);
        }
        return;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_give_existing_files_and_skip_flags_and_links() {
        let dir = std::env::temp_dir().join(format!("zenith-open-{}", std::process::id()));
        let spaced = dir.join("a b");
        std::fs::create_dir_all(&spaced).unwrap();
        let song = dir.join("song.mp3");
        let other = spaced.join("x.flac");
        std::fs::write(&song, b"").unwrap();
        std::fs::write(&other, b"").unwrap();
        let url = format!(
            "file:///{}",
            other
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
                .replace(' ', "%20")
        );
        let args = [
            "zenith.exe",
            "--next",
            "zenith://play?v=HyHNuVaZJ-k",
            "song.mp3",
            &url,
            "missing.mp3",
        ];
        let got = from_args(&args, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(Path::new(&got[0]), song);
        assert_eq!(Path::new(&got[1]), other);
        assert!(from_args(&["zenith.exe"], &dir).is_empty());
    }

    #[test]
    fn only_file_urls_become_paths() {
        let file = std::env::temp_dir().join("x.mp3");
        let urls = [
            tauri::Url::from_file_path(&file).unwrap(),
            tauri::Url::parse("https://example.com/x.mp3").unwrap(),
        ];
        assert_eq!(from_urls(&urls), vec![file.to_string_lossy().into_owned()]);
    }
}
