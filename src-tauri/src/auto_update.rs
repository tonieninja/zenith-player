use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use sha2::{Digest, Sha256};
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{AppHandle, Manager};

struct Staged {
    update: tauri_plugin_updater::Update,
    file: PathBuf,
    sha: [u8; 32],
}

static STAGED: Mutex<Option<Staged>> = Mutex::new(None);
static RELAUNCH: AtomicBool = AtomicBool::new(false);
static APPLYING: Mutex<()> = Mutex::new(());

fn staged() -> std::sync::MutexGuard<'static, Option<Staged>> {
    STAGED.lock().unwrap_or_else(|e| e.into_inner())
}

fn target_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if crate::portable::is_portable() {
        return exe
            .parent()
            .filter(|_| !crate::portable::under_scoop(&exe))
            .map(Path::to_path_buf);
    }
    match bundle_type()? {
        BundleType::Nsis => Some(std::env::temp_dir()),
        BundleType::AppImage => Path::new(&std::env::var_os("APPIMAGE")?)
            .parent()
            .map(Path::to_path_buf),
        BundleType::App | BundleType::Dmg => exe.ancestors().nth(4).map(Path::to_path_buf),
        _ => None,
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".zenith-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

pub fn supported() -> bool {
    !cfg!(debug_assertions) && target_dir().is_some_and(|d| writable(&d))
}

#[tauri::command]
pub fn auto_update_supported() -> bool {
    supported()
}

#[derive(serde::Serialize, Default, Debug, PartialEq)]
pub struct Prepared {
    checked: bool,
    version: Option<String>,
    notes: Option<String>,
}

impl Prepared {
    pub fn of(update: &tauri_plugin_updater::Update) -> Self {
        Prepared {
            checked: true,
            version: Some(update.version.clone()),
            notes: update.body.clone().filter(|b| !b.trim().is_empty()),
        }
    }
}

const HOLD_SECS: i64 = 24 * 3600;

fn held(published: Option<i64>, now: i64) -> bool {
    published.is_some_and(|p| now - p < HOLD_SECS)
}

async fn find(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    if crate::portable::is_portable() {
        return crate::portable::find_update(app).await;
    }
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn auto_update_prepare(app: AppHandle) -> Result<Prepared, String> {
    if !supported() {
        return Ok(Prepared::default());
    }
    let waiting = staged().as_ref().map(|s| Prepared::of(&s.update));
    let found = match (find(&app).await, waiting) {
        (Err(_), Some(w)) => return Ok(w),
        (r, _) => r?,
    };
    let Some(update) = found else {
        auto_update_forget();
        return Ok(Prepared {
            checked: true,
            ..Default::default()
        });
    };
    let now = crate::db::now_ms() / 1000;
    if let Some(s) = staged().as_ref() {
        if s.update.version == update.version {
            return Ok(Prepared::of(&s.update));
        }
    }
    if held(update.date.map(|d| d.unix_timestamp()), now) {
        return Ok(match staged().as_ref() {
            Some(s) => Prepared::of(&s.update),
            None => Prepared {
                checked: true,
                ..Default::default()
            },
        });
    }
    let file = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("pending-update.bin");
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    let sha = Sha256::digest(&bytes).into();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    drop(bytes);
    let prepared = Prepared::of(&update);
    crate::diag::log(format!(
        "[zenith] update {} downloaded, installs on exit",
        update.version
    ));
    *staged() = Some(Staged { update, file, sha });
    Ok(prepared)
}

fn read_verified(file: &Path, sha: &[u8; 32]) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if Sha256::digest(&bytes).as_slice() != sha {
        return Err("staged update changed on disk".into());
    }
    Ok(bytes)
}

#[tauri::command(async)]
pub fn auto_update_forget() {
    if let Some(s) = staged().take() {
        let _ = std::fs::remove_file(&s.file);
    }
}

pub fn is_staged() -> bool {
    staged().is_some()
}

#[tauri::command]
pub fn auto_update_restart(app: AppHandle) -> Result<(), String> {
    if !is_staged() {
        return Err("no update".into());
    }
    RELAUNCH.store(true, Ordering::SeqCst);
    crate::windows::graceful_shutdown(&app);
    Ok(())
}

pub fn wait_applied() {
    drop(APPLYING.lock().unwrap_or_else(|e| e.into_inner()));
}

pub fn apply_on_exit() {
    let _g = APPLYING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Staged { update, file, sha }) = staged().take() else {
        return;
    };
    let relaunch = RELAUNCH.load(Ordering::SeqCst);
    let result = read_verified(&file, &sha).and_then(|bytes| apply(&update, &bytes, relaunch));
    let _ = std::fs::remove_file(&file);
    if let Err(e) = result {
        crate::diag::warn(format!("[zenith] auto update: {e}"));
    }
}

fn apply(
    update: &tauri_plugin_updater::Update,
    bytes: &[u8],
    relaunch: bool,
) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let appimage = std::env::var_os("APPIMAGE")
        .filter(|_| cfg!(target_os = "linux"))
        .map(PathBuf::from);
    let own = appimage.or_else(|| crate::portable::is_portable().then(|| exe.clone()));
    if let Some(file) = own {
        crate::portable::swap_exe(&file, bytes).map_err(|e| e.to_string())?;
        if relaunch {
            crate::portable::relaunch_after_exit(&file);
        }
        return Ok(());
    }
    #[cfg(windows)]
    {
        run_nsis_after_exit(bytes, &update.version, relaunch).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        update.install(bytes).map_err(|e| e.to_string())?;
        if relaunch {
            crate::portable::relaunch_after_exit(&exe);
        }
        Ok(())
    }
}

#[cfg(windows)]
fn run_nsis_after_exit(bytes: &[u8], version: &str, relaunch: bool) -> std::io::Result<()> {
    let setup = std::env::temp_dir().join(format!("zenith-{version}-setup.exe"));
    std::fs::write(&setup, bytes)?;
    let args = if relaunch {
        "'/S','/UPDATE','/R'"
    } else {
        "'/S','/UPDATE'"
    };
    let script = format!(
        "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process -FilePath $env:ZENITH_SETUP -ArgumentList {args}",
        std::process::id()
    );
    crate::remote::hidden_powershell()
        .arg(script)
        .env("ZENITH_SETUP", &setup)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_waits_a_day_before_it_installs_itself() {
        let now = 1_800_000_000;
        assert!(held(Some(now - 60), now));
        assert!(held(Some(now - HOLD_SECS + 1), now));
        assert!(!held(Some(now - HOLD_SECS), now));
        assert!(held(Some(now + 300), now));
        assert!(!held(None, now));
    }

    #[test]
    fn staged_file_must_match_the_downloaded_hash() {
        let f = std::env::temp_dir().join(format!("zenith-staged-{}.bin", std::process::id()));
        std::fs::write(&f, b"verified").unwrap();
        let sha: [u8; 32] = Sha256::digest(b"verified").into();
        assert_eq!(read_verified(&f, &sha).unwrap(), b"verified");
        std::fs::write(&f, b"swapped!").unwrap();
        assert!(read_verified(&f, &sha).is_err());
        let _ = std::fs::remove_file(&f);
    }
}
