// Intl z przeglądarki przez icu.dll Windows (od 10 1703): nazwy krajów, kolejność alfabetyczna i „3 dni temu”.

/// Język aplikacji w zapisie ICU („pt-BR” → „pt_BR”).
fn locale(lang: &str) -> String {
    lang.replace('-', "_")
}

#[cfg(windows)]
mod sys {
    use std::ffi::{c_void, CString};
    use std::sync::OnceLock;
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Country = unsafe extern "C" fn(*const i8, *const i8, *mut u16, i32, *mut i32) -> i32;
    type CollOpen = unsafe extern "C" fn(*const i8, *mut i32) -> *mut c_void;
    type Coll = unsafe extern "C" fn(*mut c_void, *const u8, i32, *const u8, i32, *mut i32) -> i32;
    type RelOpen = unsafe extern "C" fn(*const i8, *mut c_void, i32, i32, *mut i32) -> *mut c_void;
    type Rel = unsafe extern "C" fn(*mut c_void, f64, i32, *mut u16, i32, *mut i32) -> i32;

    pub struct Icu {
        country: Country,
        coll_open: CollOpen,
        coll: Coll,
        rel_open: RelOpen,
        rel: Rel,
    }

    pub fn icu() -> Option<&'static Icu> {
        static ICU: OnceLock<Option<Icu>> = OnceLock::new();
        ICU.get_or_init(|| {
            // SAFETY: biblioteka systemowa zostaje załadowana do końca procesu, a typy wskaźników
            // odpowiadają deklaracjom z unicode/uloc.h, ucol.h i ureldatefmt.h (stabilne C API ICU)
            unsafe {
                let lib = LoadLibraryW(w!("icu.dll")).ok()?;
                Some(Icu {
                    country: std::mem::transmute::<unsafe extern "system" fn() -> isize, Country>(
                        GetProcAddress(lib, s!("uloc_getDisplayCountry"))?,
                    ),
                    coll_open: std::mem::transmute::<unsafe extern "system" fn() -> isize, CollOpen>(
                        GetProcAddress(lib, s!("ucol_open"))?,
                    ),
                    coll: std::mem::transmute::<unsafe extern "system" fn() -> isize, Coll>(
                        GetProcAddress(lib, s!("ucol_strcollUTF8"))?,
                    ),
                    rel_open: std::mem::transmute::<unsafe extern "system" fn() -> isize, RelOpen>(
                        GetProcAddress(lib, s!("ureldatefmt_open"))?,
                    ),
                    rel: std::mem::transmute::<unsafe extern "system" fn() -> isize, Rel>(
                        GetProcAddress(lib, s!("ureldatefmt_format"))?,
                    ),
                })
            }
        })
        .as_ref()
    }

    fn text(buf: &[u16], n: i32, status: i32) -> Option<String> {
        (status <= 0 && n > 0)
            .then(|| String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]))
    }

    impl Icu {
        pub fn country(&self, code: &str, lang: &str) -> Option<String> {
            let region = CString::new(format!("und_{code}")).ok()?;
            let lang = CString::new(lang).ok()?;
            let mut buf = [0u16; 96];
            let mut status = 0;
            // SAFETY: oba napisy kończą się zerem, a pojemność to dokładna długość bufora w jednostkach UTF-16
            let n = unsafe {
                (self.country)(
                    region.as_ptr(),
                    lang.as_ptr(),
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut status,
                )
            };
            text(&buf, n, status)
        }

        /// Collator języka; ICU zwalnia go dopiero przy końcu procesu, a sortowanie to rzadkie zdarzenie.
        pub fn sort(&self, lang: &str, names: &mut [(String, String)]) -> bool {
            let Ok(lang) = CString::new(lang) else {
                return false;
            };
            let mut status = 0;
            // SAFETY: napis kończy się zerem, a status to zwykła liczba, do której ICU wpisuje błąd
            let coll = unsafe { (self.coll_open)(lang.as_ptr(), &mut status) };
            if coll.is_null() || status > 0 {
                return false;
            }
            names.sort_by(|a, b| {
                let mut status = 0;
                // SAFETY: collator żyje do końca funkcji, a długości to rozmiary napisów UTF-8 w bajtach
                let r = unsafe {
                    (self.coll)(
                        coll,
                        a.1.as_ptr(),
                        a.1.len() as i32,
                        b.1.as_ptr(),
                        b.1.len() as i32,
                        &mut status,
                    )
                };
                r.cmp(&0)
            });
            true
        }

        /// Intl.RelativeTimeFormat z numeric: 'auto' i style: 'short'; jednostka jak URelativeDateTimeUnit.
        pub fn relative(&self, lang: &str, offset: f64, unit: i32) -> Option<String> {
            let lang = CString::new(lang).ok()?;
            let mut status = 0;
            // UDAT_STYLE_SHORT = 1, UDISPCTX_CAPITALIZATION_NONE = 0x100
            // SAFETY: napis kończy się zerem; pusty wskaźnik formatu liczb to domyślny format języka
            let fmt = unsafe {
                (self.rel_open)(lang.as_ptr(), std::ptr::null_mut(), 1, 0x100, &mut status)
            };
            if fmt.is_null() || status > 0 {
                return None;
            }
            let mut buf = [0u16; 64];
            // SAFETY: formatter jest poprawny, a pojemność to długość bufora w jednostkach UTF-16
            let n = unsafe {
                (self.rel)(
                    fmt,
                    offset,
                    unit,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut status,
                )
            };
            text(&buf, n, status)
        }
    }
}

/// Intl.DisplayNames(lang, { type: 'region' }); bez ICU zostaje sam kod kraju.
pub fn country(code: &str, lang: &str) -> String {
    #[cfg(windows)]
    if let Some(name) = sys::icu().and_then(|i| i.country(code, &locale(lang))) {
        return name;
    }
    let _ = lang;
    code.to_string()
}

/// Pary (kod, nazwa) w kolejności localeCompare języka; bez ICU po małych literach.
pub fn sort(lang: &str, names: &mut [(String, String)]) {
    #[cfg(windows)]
    if sys::icu().is_some_and(|i| i.sort(&locale(lang), names)) {
        return;
    }
    let _ = lang;
    names.sort_by_key(|n| n.1.to_lowercase());
}

const MIN_MS: i64 = 60_000;

/// ago() z utils/ago.ts: dni liczone po kalendarzu, krótszy odstęp w minutach albo godzinach.
/// `days` to różnica dat kalendarzowych, `mins` minuty od chwili wydania.
pub fn ago(days: i64, mins: i64, lang: &str) -> String {
    // URelativeDateTimeUnit: rok 0, miesiąc 2, tydzień 3, dzień 4, godzina 5, minuta 6
    let (n, unit) = if days <= 0 {
        if mins < 60 {
            (mins, 6)
        } else {
            (mins / 60, 5)
        }
    } else {
        let (size, unit) = [(365, 0), (30, 2), (7, 3), (1, 4)]
            .into_iter()
            .find(|(n, _)| days >= *n)
            .unwrap_or((1, 4));
        (days / size, unit)
    };
    #[cfg(windows)]
    if let Some(s) = sys::icu().and_then(|i| i.relative(&locale(lang), -(n as f64), unit)) {
        return s;
    }
    let _ = (lang, unit);
    format!("-{n}")
}

/// Różnica dni kalendarzowych i minut między chwilą `at` a teraz (ms od epoki, czas lokalny przez przesunięcie).
pub fn since(at_ms: i64, now_ms: i64, offset_ms: i64) -> (i64, i64) {
    let day = 24 * 60 * MIN_MS;
    let days = (now_ms + offset_ms).div_euclid(day) - (at_ms + offset_ms).div_euclid(day);
    (days, ((now_ms - at_ms) / MIN_MS).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_follow_the_calendar_not_24_hours() {
        let h = 3_600_000;
        // 23:00 wczoraj i 01:00 dziś to inny dzień, choć minęły dwie godziny
        let now = 10 * 24 * h + h;
        assert_eq!(since(now - 2 * h, now, 0), (1, 120));
        assert_eq!(since(now - 30 * MIN_MS, now, 0), (0, 30));
    }

    #[test]
    fn icu_names_match_intl() {
        // icu.dll jest w Windows 10 1703+, a inne systemy oddają kod
        if cfg!(windows) {
            assert_eq!(country("PL", "en"), "Poland");
            assert_eq!(country("DE", "pl"), "Niemcy");
            let mut v = vec![
                ("AT".to_string(), "Österreich".to_string()),
                ("PL".to_string(), "Polen".to_string()),
                ("NO".to_string(), "Norwegen".to_string()),
            ];
            sort("de", &mut v);
            assert_eq!(v[0].0, "NO");
            assert_eq!(ago(1, 1440, "en"), "yesterday");
        }
    }
}
