use std::io::Write;
use std::path::{Path, PathBuf};

use tauri::{ipc::Channel, AppHandle};

// instalatory NSIS i MSI wpisują w swoją kopię exe typ paczki, a portable to goły exe z target/release
pub fn is_portable() -> bool {
    cfg!(windows) && !cfg!(debug_assertions) && tauri::utils::platform::bundle_type().is_none()
}

#[tauri::command]
pub fn app_is_portable() -> bool {
    is_portable()
}

// Scoop trzyma exe w apps\<app>\<wersja>; podmiana rozjechałaby się z manifestem, więc aktualizuje scoop update
pub(crate) fn under_scoop(exe: &Path) -> bool {
    exe.ancestors().nth(3).is_some_and(|apps| {
        apps.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("apps"))
            && apps.with_file_name("shims").is_dir()
    })
}

pub fn cleanup_old_exe() {
    if !is_portable() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(with_suffix(&exe, "old"));
    }
}

pub(crate) async fn find_update(
    app: &AppHandle,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    if std::env::current_exe().is_ok_and(|e| under_scoop(&e)) {
        return Ok(None);
    }
    // bez własnego klucza aktualizator bierze instalator NSIS, który instaluje obok i zostawia portable stary
    let target = tauri_plugin_updater::target()
        .map(|t| format!("{t}-portable"))
        .ok_or("unsupported platform")?;
    app.updater_builder()
        .target(target)
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn portable_update_check(
    app: AppHandle,
) -> Result<Option<crate::auto_update::Prepared>, String> {
    if !is_portable() {
        return Ok(None);
    }
    Ok(find_update(&app)
        .await?
        .map(|u| crate::auto_update::Prepared::of(&u)))
}

#[tauri::command]
pub async fn portable_update_install(
    app: AppHandle,
    on_progress: Channel<Option<u32>>,
) -> Result<(), String> {
    if !is_portable() {
        return Err("not portable".into());
    }
    let update = find_update(&app).await?.ok_or("no update")?;
    crate::auto_update::auto_update_forget();
    let (mut got, mut last) = (0u64, None);
    let bytes = update
        .download(
            |n, total| {
                got += n as u64;
                let pct = total
                    .filter(|t| *t > 0)
                    .map(|t| (got * 100 / t).min(100) as u32);
                if pct != last {
                    last = pct;
                    let _ = on_progress.send(pct);
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    swap_exe(&exe, &bytes).map_err(|e| e.to_string())?;
    relaunch_after_exit(&exe);
    crate::windows::graceful_shutdown(&app);
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".");
    s.push(suffix);
    PathBuf::from(s)
}

/// Pod nazwą programu leży zawsze cała stara albo cała nowa wersja, także po zaniku prądu.
pub(crate) fn swap_exe(exe: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = with_suffix(exe, "new");
    let res = std::fs::metadata(exe)
        .and_then(|old| {
            let mut f = std::fs::File::create(&new)?;
            f.write_all(bytes)?;
            f.set_permissions(old.permissions())?;
            f.sync_all()
        })
        .and_then(|()| replace(&new, exe));
    if res.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    res
}

#[cfg(unix)]
fn replace(new: &Path, exe: &Path) -> std::io::Result<()> {
    std::fs::rename(new, exe)
}

// działający exe na Windows da się przemianować, ale nie nadpisać, więc stary odchodzi na bok jako .old
#[cfg(windows)]
fn replace(new: &Path, exe: &Path) -> std::io::Result<()> {
    let old = with_suffix(exe, "old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

// nowa wersja wystartowana przed wyjściem starej trafiłaby na blokadę jednej instancji i od razu się zamknęła
pub(crate) fn relaunch_after_exit(exe: &Path) {
    #[cfg(windows)]
    {
        // ścieżka idzie przez zmienną, bo cudzysłów ’ w nazwie folderu zamknąłby napis w skrypcie
        let script = format!(
            "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process -FilePath $env:ZENITH_RELAUNCH",
            std::process::id()
        );
        let _ = crate::remote::hidden_powershell()
            .arg(script)
            .env("ZENITH_RELAUNCH", exe)
            .spawn();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("sh")
            .arg("-c")
            .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#)
            .arg("sh")
            .arg(std::process::id().to_string())
            .arg(exe)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoop_is_recognised_by_its_apps_and_shims_folders() {
        let root = std::env::temp_dir().join(format!("zenith-scoop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe = root.join("Apps/zenith/current/zenith-player.exe");
        assert!(!under_scoop(&exe));
        std::fs::create_dir_all(root.join("shims")).unwrap();
        assert!(under_scoop(&exe));
        assert!(!under_scoop(
            &root.join("Downloads/zenith/zenith-player.exe")
        ));
        assert!(!under_scoop(Path::new("zenith-player.exe")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn swap_puts_the_new_file_in_place_with_the_old_permissions() {
        let dir = std::env::temp_dir().join(format!("zenith-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Zenith_portable.exe");
        std::fs::write(&exe, b"old").unwrap();
        #[cfg(windows)]
        std::fs::write(with_suffix(&exe, "old"), b"older").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        swap_exe(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        #[cfg(windows)]
        assert_eq!(std::fs::read(with_suffix(&exe, "old")).unwrap(), b"old");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = exe.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert!(!with_suffix(&exe, "new").exists());
        // brak pliku źródłowego: nic nie może zostać w pół drogi
        let missing = dir.join("missing.exe");
        assert!(swap_exe(&missing, b"x").is_err());
        assert!(!with_suffix(&missing, "new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
