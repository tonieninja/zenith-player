// zenith://play?v=<id>; inne adresy są ignorowane, bo link może przyjść z dowolnej strony w przeglądarce
pub fn video_id(url: &str) -> Option<String> {
    let rest = url.strip_prefix("zenith://")?;
    let (path, query) = rest.split_once('?')?;
    if path.trim_end_matches('/') != "play" {
        return None;
    }
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix("v="))
        .filter(|id| crate::downloads::valid_id(id))
        .map(str::to_string)
}

pub fn from_args<S: AsRef<str>>(args: &[S]) -> Option<String> {
    args.iter().find_map(|a| video_id(a.as_ref()))
}

pub fn deliver(id: &str) {
    send("zenith-deeplink", id);
}

/// Zdarzenie dla okna; gdy dopiero powstaje, czeka na nasłuch.
pub fn send(event: &'static str, payload: &str) {
    crate::host::deliver(event, payload, false);
}

pub fn deeplink_register(on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // AppImage startuje z tymczasowego montowania, więc w systemie zapisujemy ścieżkę do samego pliku
    let exe = std::env::var_os("APPIMAGE").map(Into::into).unwrap_or(exe);
    imp::register(on, &exe)
}

/// Jak w autostarcie: przeniesiony portable albo AppImage o nowej nazwie zostawia linki do pliku, którego już nie ma.
pub fn repair() {
    if cfg!(debug_assertions)
        || !imp::handler().is_some_and(|h| crate::autostart::gone(&imp::program(&h)))
    {
        return;
    }
    if let Err(e) = deeplink_register(true) {
        crate::diag::warn(format!("[zenith] zenith:// links not fixed: {e}"));
    }
}

/// Odinstalowanie przez MSI: link przejęty przez inną kopię, np. portable, zostaje.
#[cfg(windows)]
pub(crate) fn forget(exe: &std::path::Path) {
    if imp::handler().is_some_and(|h| h.eq_ignore_ascii_case(&imp::command(exe))) {
        let _ = imp::register(false, exe);
    }
}

/// Wartość tekstowa w gałęzi bieżącego użytkownika.
#[cfg(windows)]
pub(crate) use imp::set as set_user_value;

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    const KEY: &str = r"Software\Classes\zenith";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn set(path: &str, name: &str, value: &str) -> Result<(), String> {
        let mut key: HKEY = std::ptr::null_mut();
        let data = wide(value);
        let name = wide(name);
        // SAFETY: napisy kończą się zerem i żyją przez wywołania, długość to bajty data, a klucz z udanego
        // RegCreateKeyW zamykamy raz
        unsafe {
            if RegCreateKeyW(HKEY_CURRENT_USER, wide(path).as_ptr(), &mut key) != 0 {
                return Err(format!("registry {path}"));
            }
            let r = RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            );
            RegCloseKey(key);
            if r != 0 {
                return Err(format!("registry value {path}"));
            }
        }
        Ok(())
    }

    pub fn command(exe: &std::path::Path) -> String {
        format!("\"{}\" \"%1\"", exe.display())
    }

    pub fn program(command: &str) -> String {
        command.split('"').nth(1).unwrap_or_default().to_string()
    }

    /// Polecenie, które Windows uruchamia dziś dla zenith://.
    pub fn handler() -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: ścieżka kończy się zerem, nazwa null to wartość domyślna, a len to rozmiar buf w bajtach
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(&format!(r"{KEY}\shell\open\command")).as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        let n = (len as usize / 2).saturating_sub(1);
        (r == 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
    }

    pub fn register(on: bool, exe: &std::path::Path) -> Result<(), String> {
        if !on {
            // SAFETY: ścieżka kończy się zerem, a tymczasowy Vec żyje do końca instrukcji
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(KEY).as_ptr()) };
            return Ok(());
        }
        set(KEY, "", "URL:Zenith")?;
        set(KEY, "URL Protocol", "")?;
        let icon = format!("\"{}\",0", exe.display());
        set(&format!(r"{KEY}\DefaultIcon"), "", &icon)?;
        set(&format!(r"{KEY}\shell\open\command"), "", &command(exe))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    const FILE: &str = "zenith-url-handler.desktop";

    fn dir() -> Option<std::path::PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/share"))
            })
            .map(|d| d.join("applications"))
    }

    pub fn handler() -> Option<String> {
        let body = std::fs::read_to_string(dir()?.join(FILE)).ok()?;
        body.lines()
            .find_map(|l| l.strip_prefix("Exec="))
            .map(str::to_string)
    }

    pub fn program(exec: &str) -> String {
        crate::autostart::exec_program(exec)
    }

    pub fn register(on: bool, exe: &std::path::Path) -> Result<(), String> {
        // we Flatpaku schemat zgłasza eksportowany .desktop z manifestu, a plik w piaskownicy host by zignorował
        if std::env::var_os("FLATPAK_ID").is_some() {
            return Ok(());
        }
        let dir = dir().ok_or("no home")?;
        let file = dir.join(FILE);
        if !on {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Zenith\nNoDisplay=true\nExec={} %u\nMimeType=x-scheme-handler/zenith;\n",
            crate::autostart::exec_arg(&exe.to_string_lossy())
        );
        std::fs::write(&file, body).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("xdg-mime")
            .args(["default", FILE, "x-scheme-handler/zenith"])
            .status();
        Ok(())
    }
}

// na macOS schemat rejestruje wpis w Info.plist przy budowaniu paczki, więc przełącznik nie ma tam czego zmieniać
#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn register(_on: bool, _exe: &std::path::Path) -> Result<(), String> {
        Err("unsupported".into())
    }

    pub fn handler() -> Option<String> {
        None
    }

    pub fn program(_: &str) -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_play_links_with_a_valid_id_pass() {
        assert_eq!(
            video_id("zenith://play?v=HyHNuVaZJ-k").as_deref(),
            Some("HyHNuVaZJ-k")
        );
        assert_eq!(
            video_id("zenith://play/?t=3&v=HyHNuVaZJ-k").as_deref(),
            Some("HyHNuVaZJ-k")
        );
        assert_eq!(video_id("zenith://play?v=../../etc"), None);
        assert_eq!(video_id("zenith://play?v=HyHNuVaZJ-k%22"), None);
        assert_eq!(video_id("zenith://delete?v=HyHNuVaZJ-k"), None);
        assert_eq!(
            video_id("https://music.youtube.com/watch?v=HyHNuVaZJ-k"),
            None
        );
        let args = ["zenith.exe", "--flag", "zenith://play?v=HyHNuVaZJ-k"];
        assert_eq!(from_args(&args).as_deref(), Some("HyHNuVaZJ-k"));
        assert_eq!(from_args(&["zenith.exe"]), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_registered_command_gives_back_its_program() {
        let exe = std::path::Path::new(r"D:\Moje programy\Zenith.exe");
        assert_eq!(imp::program(&imp::command(exe)), exe.to_string_lossy());
    }
}
