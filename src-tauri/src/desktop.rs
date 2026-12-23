//! To, co silnik i okno wiedzą o pulpicie: wersja Windows, materiał okna, tożsamość na pasku i przypinanie w KWin.
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};

/// Mica i Acrylic w tej postaci są od Windows 11 22H2; wcześniej okno zostaje przy zwykłym tle.
pub fn glass_supported() -> bool {
    #[cfg(windows)]
    return build() >= 22621;
    #[cfg(not(windows))]
    false
}

/// Wybrany materiał jako wartość DWM_SYSTEMBACKDROP_TYPE.
pub fn glass() -> Option<u32> {
    let kind = match crate::prefs::value("zenith_glass")?.as_str() {
        "mica" => 2,
        "acrylic" => 3,
        _ => return None,
    };
    glass_supported().then_some(kind)
}

/// Numer kompilacji Windows; 0, gdy rejestr go nie oddał.
#[cfg(windows)]
pub fn build() -> u32 {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0"
        .encode_utf16()
        .collect();
    let name: Vec<u16> = "CurrentBuildNumber\0".encode_utf16().collect();
    let mut buf = [0u16; 16];
    let mut len = std::mem::size_of_val(&buf) as u32;
    // SAFETY: bufor i jego rozmiar są lokalne, a napisy kończą się zerem
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return 0;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
        .trim()
        .parse()
        .unwrap_or(0)
}

// skróty z instalatorów mają AUMID równy identyfikatorowi, a start wprost z exe (autostart, zenith://, aktualizacja)
// dostałby ID ze ścieżki i drugi przycisk na pasku zadań obok przypiętej ikony
#[cfg(windows)]
pub fn set_app_id(id: &str) -> bool {
    let id = windows_core::HSTRING::from(id);
    // SAFETY: HSTRING żyje przez wywołanie
    unsafe { ::windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) }.is_ok()
}

// na Waylandzie okno nie przypnie się samo na wierzchu; w KWin ustawia je tylko jego własny skrypt
#[cfg(target_os = "linux")]
pub(crate) static KWIN_PINS: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
pub(crate) fn kwin_pin_aux_windows() {
    std::thread::spawn(|| {
        let run = || -> Result<(), Box<dyn std::error::Error>> {
            const KWIN: Option<&str> = Some("org.kde.KWin");
            const SCRIPTING: Option<&str> = Some("org.kde.kwin.Scripting");
            let conn = zbus::blocking::Connection::session()?;
            let mut dir = std::env::var_os("XDG_RUNTIME_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            // z piaskownicy Flatpaka KWin widzi tylko ten jeden katalog, pod tą samą ścieżką
            if let Some(id) = std::env::var_os("FLATPAK_ID") {
                dir = dir.join("app").join(id);
            }
            let file = dir.join(format!("zenith-kwin-pin-{}.js", std::process::id()));
            // KWin 6 ma stackingOrder i windowAdded, KWin 5 clientList() i clientAdded
            const PIN_JS: &str = r#"function pin(w) {
  if (w && w.pid == ZENITH_PID && /^Zenith (Lyrics|Mini)/.test(w.caption)) {
    w.keepAbove = true;
    w.skipTaskbar = true;
    w.onAllDesktops = true;
  }
}
(workspace.stackingOrder || workspace.clientList()).forEach(pin);
(workspace.windowAdded || workspace.clientAdded).connect(pin);
"#;
            let js = PIN_JS.replace("ZENITH_PID", &std::process::id().to_string());
            let _ = std::fs::remove_file(&file);
            // create_new nie pójdzie za dowiązaniem podłożonym we wspólnym /tmp ani nie nadpisze cudzego pliku
            std::io::Write::write_all(
                &mut std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&file)?,
                js.as_bytes(),
            )?;
            let path = file.to_string_lossy().to_string();
            let _ = conn.call_method(
                KWIN,
                "/Scripting",
                SCRIPTING,
                "unloadScript",
                &("zenith-pin",),
            );
            conn.call_method(
                KWIN,
                "/Scripting",
                SCRIPTING,
                "loadScript",
                &(path.as_str(), "zenith-pin"),
            )?;
            conn.call_method(KWIN, "/Scripting", SCRIPTING, "start", &())?;
            Ok(())
        };
        match run() {
            Ok(()) => KWIN_PINS.store(true, Ordering::SeqCst),
            Err(e) => crate::diag::debug(format!("[zenith] kwin pin unavailable: {e}")),
        }
    });
}

#[cfg(all(windows, test))]
mod app_id_tests {
    #[test]
    fn the_process_gets_the_app_id_its_shortcuts_carry() {
        use ::windows::Win32::System::Com::CoTaskMemFree;
        use ::windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
        assert!(super::set_app_id("com.zenithplayer.test"));
        // SAFETY: napis przydziela system, a CoTaskMemFree zwalnia go po skopiowaniu
        let got = unsafe { GetCurrentProcessExplicitAppUserModelID() }.unwrap();
        // SAFETY: jak wyżej
        let id = unsafe { got.to_string() }.unwrap();
        // SAFETY: jak wyżej
        unsafe { CoTaskMemFree(Some(got.0 as *const _)) };
        assert_eq!(id, "com.zenithplayer.test");
    }
}
