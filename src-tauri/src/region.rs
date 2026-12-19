use std::sync::{Mutex, OnceLock};

// kraj spoza tej listy YouTube Music odrzuca błędem 400 przy każdym zapytaniu
const REGIONS: [&str; 111] = [
    "AE", "AM", "AR", "AT", "AU", "AZ", "BA", "BD", "BE", "BG", "BH", "BO", "BR", "BY", "CA", "CH",
    "CL", "CO", "CR", "CY", "CZ", "DE", "DK", "DO", "DZ", "EC", "EE", "EG", "ES", "FI", "FR", "GB",
    "GE", "GH", "GR", "GT", "HK", "HN", "HR", "HU", "ID", "IE", "IL", "IN", "IQ", "IS", "IT", "JM",
    "JO", "JP", "KE", "KH", "KR", "KW", "KZ", "LA", "LB", "LI", "LK", "LT", "LU", "LV", "LY", "MA",
    "MD", "ME", "MK", "MT", "MX", "MY", "NG", "NI", "NL", "NO", "NP", "NZ", "OM", "PA", "PE", "PG",
    "PH", "PK", "PL", "PR", "PT", "PY", "QA", "RO", "RS", "RU", "SA", "SE", "SG", "SI", "SK", "SN",
    "SV", "TH", "TN", "TR", "TW", "TZ", "UA", "UG", "US", "UY", "VE", "VN", "YE", "ZA", "ZW",
];

static CHOSEN: Mutex<Option<&str>> = Mutex::new(None);

fn known(code: &str) -> Option<&'static str> {
    REGIONS.into_iter().find(|r| *r == code)
}

fn chosen() -> std::sync::MutexGuard<'static, Option<&'static str>> {
    CHOSEN.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(windows)]
fn system_code() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetGeoInfoW, GetUserGeoID, GEOCLASS_NATION, GEO_ISO2};
    let mut buf = [0u16; 8];
    // SAFETY: przekazana długość to dokładnie pojemność buf w jednostkach UTF-16
    let n = unsafe {
        let id = GetUserGeoID(GEOCLASS_NATION);
        GetGeoInfoW(id, GEO_ISO2, buf.as_mut_ptr(), buf.len() as i32, 0)
    };
    let end = buf.iter().position(|c| *c == 0)?;
    (n > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

// okna z Findera nie mają LANG, więc format kraju zna tylko AppleLocale
#[cfg(target_os = "macos")]
fn system_code() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .output()
        .ok()?;
    country_of(&String::from_utf8_lossy(&out.stdout))
}

// kraj formatów bywa inny niż język: LANG=en_US przy LC_TIME=pl_PL
#[cfg(not(any(windows, target_os = "macos")))]
fn system_code() -> Option<String> {
    ["LC_ALL", "LC_MONETARY", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| country_of(&std::env::var(k).ok()?))
}

#[cfg_attr(windows, allow(dead_code))]
fn country_of(locale: &str) -> Option<String> {
    let code = locale.split('_').nth(1)?.get(..2)?;
    code.bytes()
        .all(|b| b.is_ascii_uppercase())
        .then(|| code.to_string())
}

fn system() -> Option<&'static str> {
    static SYSTEM: OnceLock<Option<&str>> = OnceLock::new();
    // testy sprawdzają zapytania, więc nie mogą zależeć od kraju komputera
    *SYSTEM.get_or_init(|| {
        (!cfg!(test))
            .then(system_code)
            .flatten()
            .and_then(|c| known(&c))
    })
}

/// Kraj dla YouTube Music: wybrany, potem systemowy, a na końcu ten od języka.
pub(crate) fn content(by_language: &'static str) -> &'static str {
    chosen().or_else(system).unwrap_or(by_language)
}

/// Kraj wybrany w ustawieniach; systemowy i ten od języka się nie liczą.
pub(crate) fn picked() -> bool {
    chosen().is_some()
}

pub(crate) fn restore() {
    *chosen() = crate::prefs::value("zenith_region").and_then(|c| known(&c));
}

/// Okno natywne: zapis i ustawienie od razu; pusty kod wraca do kraju z systemu.
pub fn set_region(code: &str) {
    *chosen() = known(code);
    match known(code) {
        Some(c) => crate::prefs::put("zenith_region", c),
        None => crate::prefs::clear("zenith_region"),
    }
}

#[tauri::command]
pub fn content_regions() -> Vec<&'static str> {
    REGIONS.to_vec()
}

#[tauri::command(async)]
pub fn set_content_region(webview: tauri::Webview, code: String) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    *chosen() = known(&code);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_countries_youtube_music_accepts_get_through() {
        assert_eq!(known("PL"), Some("PL"));
        for bad in ["CN", "XX", "pl", ""] {
            assert_eq!(known(bad), None, "{bad}");
        }
        assert_eq!(content("US"), "US");
    }

    #[test]
    fn the_country_comes_from_the_second_half_of_a_locale() {
        assert_eq!(country_of("en_PL.UTF-8").as_deref(), Some("PL"));
        assert_eq!(country_of("pt_BR").as_deref(), Some("BR"));
        for none in ["C", "C.UTF-8", "en", "en_", "es_419"] {
            assert_eq!(country_of(none), None, "{none}");
        }
    }
}
