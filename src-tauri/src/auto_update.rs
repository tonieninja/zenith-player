use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use sha2::{Digest, Sha256};
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{AppHandle, Manager, ResourceId, Webview};
use tauri_plugin_updater::{Update, UpdaterExt};

// paczka czeka na dysku, nie w RAM (AppImage ~150 MB); skrót łapie podmianę pliku przed instalacją przy zamknięciu
struct Staged {
    update: Update,
    file: PathBuf,
    sha: [u8; 32],
}

static STAGED: Mutex<Option<Staged>> = Mutex::new(None);
static RELAUNCH: AtomicBool = AtomicBool::new(false);
static APPLYING: Mutex<()> = Mutex::new(());

fn staged() -> std::sync::MutexGuard<'static, Option<Staged>> {
    STAGED.lock().unwrap_or_else(|e| e.into_inner())
}

// katalog, w którym leży podmieniany plik; bez prawa zapisu macOS pytałby o hasło, a to już nie jest cicho
fn target_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if crate::portable::is_portable() {
        return exe
            .parent()
            .filter(|_| !crate::portable::under_scoop(&exe))
            .map(Path::to_path_buf);
    }
    dir_for(&bundle_type()?, &exe, std::env::var_os("APPIMAGE"))
}

fn dir_for(kind: &BundleType, exe: &Path, appimage: Option<OsString>) -> Option<PathBuf> {
    match kind {
        BundleType::Nsis => Some(std::env::temp_dir()),
        BundleType::AppImage => Path::new(&appimage?).parent().map(Path::to_path_buf),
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
#[derive(serde::Serialize, Default)]
pub struct Prepared {
    checked: bool,
    version: Option<String>,
    notes: Option<String>,
}

impl Prepared {
    fn of(update: &Update) -> Self {
        Prepared {
            checked: true,
            version: Some(update.version.clone()),
            notes: update.body.clone().filter(|b| !b.trim().is_empty()),
        }
    }
}

const HOLD_SECS: i64 = 24 * 3600;

// doba na wycofanie wadliwego wydania, zanim rozejdzie się samo; ręczne sprawdzenie i wersje próbne nie czekają
fn held(version: &str, published: Option<i64>, now: i64) -> bool {
    !version.contains('-') && published.is_some_and(|p| now - p < HOLD_SECS)
}

// strona składa ten plik z ostatniego wydania, także próbnego, które releases/latest na GitHubie pomija
const BETA_FEED: &str = "https://zenithplayer.me/beta/latest.json";

type Found<T> = Result<Option<T>, String>;

async fn check(app: &AppHandle, beta: bool) -> Found<Update> {
    let mut builder = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(10));
    if let Some(target) = crate::portable::update_target()? {
        builder = builder.target(target);
    }
    if beta {
        let feed = url::Url::parse(BETA_FEED).map_err(|e| e.to_string())?;
        builder = builder.endpoints(vec![feed]).map_err(|e| e.to_string())?;
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

// milczenie jednego źródła nie znaczy, że nowszej wersji nie ma, więc wtedy liczy się jego błąd
fn newest<T>(a: Found<T>, b: Found<T>, version: impl Fn(&T) -> &str) -> Found<T> {
    let parsed = |u: &T| semver::Version::parse(version(u)).ok();
    match (a, b) {
        (Ok(Some(a)), Ok(Some(b))) => Ok(Some(if parsed(&b) > parsed(&a) { b } else { a })),
        (Ok(Some(u)), _) | (_, Ok(Some(u))) => Ok(Some(u)),
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => Ok(None),
    }
}

pub(crate) async fn find(app: &AppHandle, beta: bool) -> Found<Update> {
    if crate::portable::managed() {
        return Ok(None);
    }
    let stable = check(app, false).await;
    if !beta {
        return stable;
    }
    newest(stable, check(app, true).await, |u| &u.version)
}

/// Pola, z których okno składa `Update` z wtyczki; jej własne `check` nie przyjmuje adresu kanału próbnego.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    rid: ResourceId,
    current_version: String,
    version: String,
    body: Option<String>,
    raw_json: serde_json::Value,
}

#[tauri::command]
pub async fn update_check(webview: Webview, beta: bool) -> Result<Option<Offer>, String> {
    Ok(find(webview.app_handle(), beta).await?.map(|u| Offer {
        current_version: u.current_version.clone(),
        version: u.version.clone(),
        body: u.body.clone().filter(|b| !b.trim().is_empty()),
        raw_json: u.raw_json.clone(),
        rid: webview.resources_table().add(u),
    }))
}

#[tauri::command]
pub async fn auto_update_prepare(app: AppHandle, beta: bool) -> Result<Prepared, String> {
    if !supported() {
        return Ok(Prepared::default());
    }
    let waiting = staged().as_ref().map(|s| Prepared::of(&s.update));
    let found = match (find(&app, beta).await, waiting) {
        (Err(_), Some(w)) => return Ok(w),
        (r, _) => r?,
    };
    let Some(update) = found else {
        // pobrana wcześniej wersja zniknęła z latest.json, czyli została wycofana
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
    let published = update.date.map(|d| d.unix_timestamp());
    if held(&update.version, published, now) {
        return Ok(match staged().as_ref() {
            Some(s) => Prepared::of(&s.update),
            None => Prepared {
                checked: true,
                ..Default::default()
            },
        });
    }
    // katalog cache, nie temp: /tmp bywa w tmpfs, czyli znowu w RAM
    let file = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("pending-update.bin");
    // download sprawdza podpis z latest.json, więc na dysk trafia tylko zweryfikowana paczka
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

/// Awaryjne wyjście czeka na podmianę plików; ucięta zostawiłaby połowę programu.
pub fn wait_applied() {
    drop(APPLYING.lock().unwrap_or_else(|e| e.into_inner()));
}

// wołane z RunEvent::Exit: instalacja w trakcie grania podmieniałaby pliki działającego procesu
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

fn apply(update: &Update, bytes: &[u8], relaunch: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // wtyczka pisałaby nowy AppImage prosto pod starą nazwą i dopiero na końcu nadawała mu prawo uruchamiania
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

// install() z wtyczki dokłada /R, więc instalator po cichej aktualizacji przy zamykaniu otworzyłby Zenith z powrotem
#[cfg(windows)]
fn run_nsis_after_exit(bytes: &[u8], version: &str, relaunch: bool) -> std::io::Result<()> {
    let setup = std::env::temp_dir().join(format!("zenith-{version}-setup.exe"));
    std::fs::write(&setup, bytes)?;
    crate::remote::hidden_powershell()
        .arg(nsis_script(std::process::id(), relaunch))
        .env("ZENITH_SETUP", &setup)
        .spawn()
        .map(|_| ())
}

#[cfg(windows)]
fn nsis_script(pid: u32, relaunch: bool) -> String {
    let relaunch = if relaunch { ",'/R'" } else { "" };
    format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath $env:ZENITH_SETUP -ArgumentList '/S','/UPDATE'{relaunch}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_package_updates_in_its_own_place() {
        let dir = |kind, exe, image: Option<&str>| {
            dir_for(&kind, Path::new(exe), image.map(OsString::from))
        };
        let path = |p: &str| Some(PathBuf::from(p));
        let mac = "/Applications/Zenith.app/Contents/MacOS/zenith-player";
        let linux = "/usr/bin/zenith-player";
        assert_eq!(dir(BundleType::App, mac, None), path("/Applications"));
        assert_eq!(dir(BundleType::Dmg, mac, None), path("/Applications"));
        assert_eq!(
            dir(
                BundleType::AppImage,
                "/tmp/.mount_Zen/usr/bin/zenith-player",
                Some("/home/a/Zenith.AppImage")
            ),
            path("/home/a")
        );
        // AppImage uruchomiony po rozpakowaniu nie ma pliku, który dałoby się podmienić
        assert_eq!(dir(BundleType::AppImage, linux, None), None);
        assert_eq!(
            dir(BundleType::Nsis, "C:/Zenith/zenith-player.exe", None),
            Some(std::env::temp_dir())
        );
        for asks_for_a_password in [BundleType::Deb, BundleType::Rpm, BundleType::Msi] {
            assert_eq!(dir(asks_for_a_password, linux, None), None);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_installer_reopens_zenith_only_after_a_restart_for_the_update() {
        let quiet = nsis_script(7, false);
        assert!(quiet.starts_with("Wait-Process -Id 7 "));
        assert!(quiet.ends_with("-ArgumentList '/S','/UPDATE'"));
        assert!(nsis_script(7, true).ends_with("'/S','/UPDATE','/R'"));
    }

    #[test]
    fn a_release_waits_a_day_before_it_installs_itself() {
        let now = 1_800_000_000;
        let held = |published| held("4.11.0", published, now);
        assert!(held(Some(now - 60)));
        assert!(held(Some(now - HOLD_SECS + 1)));
        assert!(!held(Some(now - HOLD_SECS)));
        // zegar komputera trochę spóźniony względem GitHuba
        assert!(held(Some(now + 300)));
        assert!(!held(None));
        assert!(!super::held("4.11.0-rc.1", Some(now - 60), now));
    }

    #[test]
    fn the_beta_channel_takes_the_newer_of_the_two_versions() {
        let pick = |a: Found<&'static str>, b| newest(a, b, |v| v);
        let (old, rc, done) = ("4.10.3", "4.11.0-rc.10", "4.11.0");
        assert_eq!(pick(Ok(Some(old)), Ok(Some(rc))), Ok(Some(rc)));
        assert_eq!(pick(Ok(Some(rc)), Ok(Some("4.11.0-rc.9"))), Ok(Some(rc)));
        assert_eq!(pick(Ok(Some(done)), Ok(Some(rc))), Ok(Some(done)));
        assert_eq!(pick(Ok(None), Ok(Some(rc))), Ok(Some(rc)));
        assert_eq!(pick(Err("x".into()), Ok(Some(rc))), Ok(Some(rc)));
        assert_eq!(pick(Ok(None), Ok(None)), Ok(None));
        assert_eq!(pick(Ok(None), Err("x".into())), Err("x".into()));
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
