//! Nazwy czcionek zainstalowanych w systemie, jako podpowiedzi przy wyborze czcionki interfejsu.

/// Pusta lista znaczy tylko brak podpowiedzi; nazwę da się wpisać ręcznie.
pub fn system_fonts() -> Vec<String> {
    let mut names = installed();
    // „@” to pionowe odmiany czcionek azjatyckich, a kropka ukryte czcionki macOS
    names.retain(|n| !n.is_empty() && !n.starts_with(['@', '.']));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

#[cfg(windows)]
fn installed() -> Vec<String> {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW, RASTER_FONTTYPE,
        SYMBOL_CHARSET, TEXTMETRICW,
    };
    unsafe extern "system" fn each(
        font: *const LOGFONTW,
        _: *const TEXTMETRICW,
        kind: u32,
        out: LPARAM,
    ) -> i32 {
        // SAFETY: GDI daje ważny LOGFONTW na czas wywołania, a out to &raw mut names z installed, nieużywane
        // nigdzie indziej, dopóki trwa synchroniczne EnumFontFamiliesExW
        let (font, out) = unsafe { (&*font, &mut *(out as *mut Vec<String>)) };
        // okno nie umie rysować map bitowych, a znakami z Wingdings nie da się czytać
        if kind == RASTER_FONTTYPE || font.lfCharSet == SYMBOL_CHARSET {
            return 1;
        }
        let name = &font.lfFaceName;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        out.push(String::from_utf16_lossy(&name[..end]));
        1
    }
    let mut names = Vec::new();
    // SAFETY: LOGFONTW z zer jest poprawny, names żyje przez całe wyliczanie, a DC ekranu zwalniamy raz
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let mut all: LOGFONTW = std::mem::zeroed();
        all.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &all, Some(each), (&raw mut names) as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    names
}

#[cfg(target_os = "linux")]
fn installed() -> Vec<String> {
    std::process::Command::new("fc-list")
        .args(["--format", "%{family[0]}\n"])
        .output()
        .map(|o| {
            let text = String::from_utf8_lossy(&o.stdout);
            text.lines().map(|l| l.trim().to_string()).collect()
        })
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn installed() -> Vec<String> {
    Vec::new()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn lists_the_fonts_every_windows_has() {
        let names = super::system_fonts();
        assert!(names.iter().any(|n| n == "Segoe UI"));
        assert!(names.iter().all(|n| !n.starts_with('@')));
        assert!(names.windows(2).all(|w| w[0] != w[1]));
    }
}
