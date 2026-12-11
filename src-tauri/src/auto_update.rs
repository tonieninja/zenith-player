use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::AppHandle;

struct Staged {
    update: tauri_plugin_updater::Update,
    bytes: Vec<u8>,
}

static STAGED: Mutex<Option<Staged>> = Mutex::new(None);
static RELAUNCH: AtomicBool = AtomicBool::new(false);

fn staged() -> std::sync::MutexGuard<'static, Option<Staged>> {
    STAGED.lock().unwrap_or_else(|e| e.into_inner())
}

// katalog, w którym leży podmieniany plik; bez prawa zapisu macOS pytałby o hasło, a to już nie jest cicho
fn target_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if crate::portable::is_portable() {
        return exe.parent().map(Path::to_path_buf);
    }
    match bundle_type()? {
        BundleType::Nsis => Some(std::env::temp_dir()),
        BundleType::AppImage => Path::new(&std::env::var_os("APPIMAGE")?)
            .parent()
            .map(Path::to_path_buf),
        BundleType::App | BundleType::Dmg => exe.ancestors().nth(4).map(Path::to_path_buf),
        // deb, rpm i msi instalują się przez pkexec albo UAC z pytaniem, więc zostaje im ręczny przycisk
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

/// `checked` bez wersji znaczy, że latest.json już pobrano i nowszej nie ma, więc okno nie pyta drugi raz.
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

#[tauri::command]
pub async fn auto_update_prepare(app: AppHandle) -> Result<Prepared, String> {
    if !supported() {
        return Ok(Prepared::default());
    }
    if let Some(s) = staged().as_ref() {
        return Ok(Prepared::of(&s.update));
    }
    let found = if crate::portable::is_portable() {
        crate::portable::find_update(&app).await?
    } else {
        use tauri_plugin_updater::UpdaterExt;
        let updater = app.updater().map_err(|e| e.to_string())?;
        updater.check().await.map_err(|e| e.to_string())?
    };
    let Some(update) = found else {
        return Ok(Prepared {
            checked: true,
            ..Default::default()
        });
    };
    // download sprawdza podpis z latest.json, więc w pamięci zostaje tylko zweryfikowana paczka
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    let prepared = Prepared::of(&update);
    crate::diag::log(format!(
        "[zenith] update {} downloaded, installs on exit",
        update.version
    ));
    *staged() = Some(Staged { update, bytes });
    Ok(prepared)
}

#[tauri::command]
pub fn auto_update_forget() {
    staged().take();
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

// wołane z RunEvent::Exit: instalacja w trakcie grania podmieniałaby pliki działającego procesu
pub fn apply_on_exit() {
    let Some(Staged { update, bytes }) = staged().take() else {
        return;
    };
    let relaunch = RELAUNCH.load(Ordering::SeqCst);
    let result = apply(&update, &bytes, relaunch);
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
    if crate::portable::is_portable() {
        crate::portable::swap_exe(&exe, bytes).map_err(|e| e.to_string())?;
        if relaunch {
            crate::portable::relaunch_after_exit(&exe);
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
            let path = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .unwrap_or(exe);
            crate::portable::relaunch_after_exit(&path);
        }
        Ok(())
    }
}

// install() z wtyczki dokłada /R, więc instalator po cichej aktualizacji przy zamykaniu otworzyłby Zenith z powrotem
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
