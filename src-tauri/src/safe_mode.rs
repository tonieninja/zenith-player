use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const ENV: &str = "ZENITH_SAFE_MODE";
const LIMIT: u32 = 2;
// wtyczka, która wywraca aplikację zaraz po pokazaniu okna, też jest nieudanym startem
const STABLE: Duration = Duration::from_secs(10);
// okno zamknięte szybciej, niż zdążyło się wczytać, zamknął człowiek, a nie awaria
const QUICK: Duration = Duration::from_secs(5);

static ON: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static START: OnceLock<(Instant, Option<PathBuf>)> = OnceLock::new();

pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

/// Tylko odczyt: woła go też drugi proces, który oddaje pliki i linki działającej aplikacji.
pub fn begin(identifier: &str) {
    let file = data_dir().map(|d| d.join(identifier).join("failed-starts"));
    let failed = file.as_deref().map_or(0, failed_starts);
    let env = std::env::var(ENV).ok();
    // aplikacja uruchomiona stąd ponownie ma zdecydować sama
    std::env::remove_var(ENV);
    let args: Vec<String> = std::env::args().skip(1).collect();
    ON.store(
        decide(&args, shift_held, failed, env.as_deref()),
        Ordering::SeqCst,
    );
    let _ = START.set((Instant::now(), file));
}

fn decide(args: &[String], shift: impl Fn() -> bool, failed: u32, env: Option<&str>) -> bool {
    match env {
        Some("0") => false,
        Some(_) => true,
        // przy autostarcie i otwieraniu plików Shift jest wciśnięty z innego powodu
        None => {
            failed >= LIMIT || args.iter().any(|a| a == "--safe-mode") || args.is_empty() && shift()
        }
    }
}

fn failed_starts(file: &Path) -> u32 {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Wtyczka Tauri, bo jej setup rusza po sprawdzeniu drugiej instancji, a przed budową okna.
pub fn counter<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("start-counter")
        .setup(|_, _| {
            // próby kart graficznych mają na Linuksie własny licznik i własne stopnie
            if !crate::webview_tuning::probing() {
                started();
            }
            Ok(())
        })
        .build()
}

/// Start jest nieudany, dopóki okno nie przeżyje `STABLE` albo ktoś go nie zamknie.
pub fn started() {
    if let Some(file) = file() {
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, (failed_starts(file) + 1).to_string());
    }
}

/// Program uruchomiony stąd ponownie startuje zwyczajnie: restart powtarza argumenty, więc --safe-mode by wróciło.
pub fn leave() {
    std::env::set_var(ENV, "0");
}

fn file() -> Option<&'static Path> {
    START.get()?.1.as_deref()
}

fn forget() {
    if let Some(file) = file() {
        let _ = std::fs::remove_file(file);
    }
}

pub fn ui_ready() {
    if READY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(STABLE);
        forget();
    });
}

pub fn closed() {
    let quick = START.get().is_some_and(|(at, _)| at.elapsed() < QUICK);
    if READY.load(Ordering::SeqCst) || quick {
        forget();
    }
}

#[tauri::command]
pub fn safe_mode() -> bool {
    on()
}

#[tauri::command]
pub fn safe_mode_leave(app: tauri::AppHandle) {
    leave();
    app.request_restart();
}

#[cfg(windows)]
pub(crate) fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
pub(crate) fn data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
}

#[cfg(target_os = "linux")]
pub(crate) fn data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

#[cfg(windows)]
fn shift_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    // SAFETY: GetAsyncKeyState nie ma warunków wstępnych
    unsafe { GetAsyncKeyState(VK_SHIFT.into()) < 0 }
}

#[cfg(target_os = "macos")]
fn shift_held() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // stan całej sesji użytkownika i bit kCGEventFlagMaskShift
    // SAFETY: CGEventSourceFlagsState nie ma warunków wstępnych, a 0 to poprawny identyfikator stanu
    unsafe { CGEventSourceFlagsState(0) & 0x20000 != 0 }
}

// Wayland nie oddaje stanu klawiatury bez okna; tam jest akcja „Tryb awaryjny” pod prawym przyciskiem ikony
#[cfg(target_os = "linux")]
fn shift_held() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn starts_safe_when_asked_or_after_two_failed_starts() {
        assert!(!decide(&[], || false, 0, None));
        assert!(!decide(&[], || false, 1, None));
        assert!(decide(&[], || false, 2, None));
        assert!(decide(&args(&["--safe-mode"]), || false, 0, None));
        assert!(decide(&[], || true, 0, None));
        assert!(!decide(&args(&["C:\\a.mp3"]), || true, 0, None));
        assert!(!decide(&args(&["--safe-mode"]), || true, 5, Some("0")));
        assert!(decide(&[], || false, 0, Some("1")));
    }

    #[test]
    fn a_broken_counter_is_no_failed_starts() {
        let file = std::env::temp_dir().join(format!("zenith-starts-{}", std::process::id()));
        assert_eq!(failed_starts(&file), 0);
        std::fs::write(&file, "2\n").unwrap();
        assert_eq!(failed_starts(&file), 2);
        std::fs::write(&file, "?").unwrap();
        assert_eq!(failed_starts(&file), 0);
        std::fs::remove_file(&file).unwrap();
    }
}
