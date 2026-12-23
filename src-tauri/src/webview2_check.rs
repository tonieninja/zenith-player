//! WebView2 potrzebne jest tylko do logowania, więc brakujące instaluje dopiero ono, a nie instalator Zenitha.
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
};

const BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
// najstarsza wersja, w której działa strona logowania Google
const MIN_MAJOR: u32 = 111;
const MANUAL_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

/// Pyta loader WebView2, więc widzi to samo co start okna: też wersję fixed, Edge Beta i Dev oraz zasady firmowe.
fn installed() -> Option<u32> {
    use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
    let mut version = windows_core::PWSTR::null();
    // SAFETY: wskaźnik na zmienną lokalną; napis zwalnia take_pwstr
    unsafe { GetAvailableCoreWebView2BrowserVersionString(None, &mut version) }.ok()?;
    major(&webview2_com::take_pwstr(version))
}

fn msg(text: &str, flags: u32) {
    let t = wide(text);
    let c = wide("Zenith");
    // SAFETY: oba napisy kończą się zerem i żyją przez wywołanie
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            flags | MB_OK | MB_SETFOREGROUND,
        )
    };
}

// sam podpis Authenticode bez sprawdzania wydawcy wystarcza, bo plik idzie tylko z go.microsoft.com po https
fn signed(path: &std::path::Path) -> bool {
    use windows_sys::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
        WTD_UI_NONE,
    };
    let p = wide(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: p.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    // SAFETY: sama struktura C z liczbami i wskaźnikami, dla której zera są poprawną wartością początkową
    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous.pFile = &mut file;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `file`, `p` i `action` żyją dłużej niż oba wywołania, a drugie zamyka stan otwarty pierwszym
    let mut call = |d: &mut WINTRUST_DATA| unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            (d as *mut WINTRUST_DATA).cast(),
        )
    };
    let r = call(&mut data);
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    call(&mut data);
    r == 0
}

fn install() -> Result<(), String> {
    // nazwa z PID-em: inny program nie podłoży wcześniej pliku o znanej nazwie w %TEMP%
    let path = std::env::temp_dir().join(format!("zenith-wv2-{}.exe", std::process::id()));
    let bytes = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .https_only(true)
        .build()
        .and_then(|c| c.get(BOOTSTRAPPER_URL).send())
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| format!("download: {e}"))?;
    std::fs::write(&path, &bytes).map_err(|e| format!("write: {e}"))?;
    if !signed(&path) {
        let _ = std::fs::remove_file(&path);
        return Err("installer signature check failed".into());
    }
    let st = std::process::Command::new(&path)
        .args(["/silent", "/install"])
        .status()
        .map_err(|e| format!("run: {e}"))?;
    let _ = std::fs::remove_file(&path);
    if !st.success() {
        return Err(format!("installer exit code {:?}", st.code()));
    }
    Ok(())
}

pub fn ensure() -> bool {
    let recent = || installed().is_some_and(|v| v >= MIN_MAJOR);
    if recent() {
        return true;
    }
    msg(
        "Zenith potrzebuje Microsoft Edge WebView2, a na tym komputerze go nie ma albo jest za stary.\n\
         Bez niego nie można się zalogować. Po kliknięciu OK Zenith sam go pobierze i zainstaluje. To może chwilę potrwać.\n\n\
         Zenith needs the Microsoft Edge WebView2 Runtime, and it's missing or too old on this PC.\n\
         You can't sign in without it. Click OK and Zenith will download and install it. This can take a moment.",
        MB_ICONINFORMATION,
    );
    let res = install();
    if res.is_ok() && recent() {
        return true;
    }
    let why = res
        .err()
        .unwrap_or_else(|| "runtime still missing or too old".into());
    msg(
        &format!(
            "Nie udało się zainstalować WebView2 ({why}).\n\
             Sprawdź połączenie z internetem albo pobierz i zainstaluj ręcznie:\n{MANUAL_URL}\n\n\
             WebView2 could not be installed ({why}).\n\
             Check your internet connection or download and install it manually:\n{MANUAL_URL}"
        ),
        MB_ICONERROR,
    );
    // stary, ale działający: użytkownik zna już powód, a część wersji jeszcze coś pokaże
    installed().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_read_from_every_channel_name() {
        assert_eq!(major("143.0.3650.80"), Some(143));
        assert_eq!(major("144.0.3700.5 beta"), Some(144));
        assert_eq!(major(""), None);
    }
}
