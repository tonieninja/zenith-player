// Intl z przeglądarki przez icu.dll Windows (od 10 1703): nazwy krajów, daty i kolejność alfabetyczna.
// Linux i macOS biorą kraje i daty z regions-table.txt (scripts/intl-names.mjs), bo ICU nie ma tam pod stałą nazwą.

/// Język aplikacji w zapisie ICU („pt-BR” → „pt_BR”).
#[cfg_attr(not(windows), allow(dead_code))]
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
    type DateOpen = unsafe extern "C" fn(i32, i32, *const i8, *const u16, i32, *const u16, i32, *mut i32) -> *mut c_void;
    type DateFormat = unsafe extern "C" fn(*const c_void, f64, *mut u16, i32, *mut c_void, *mut i32) -> i32;
    type DateClose = unsafe extern "C" fn(*mut c_void);
    type Coll = unsafe extern "C" fn(*mut c_void, *const u8, i32, *const u8, i32, *mut i32) -> i32;

    pub struct Icu {
        country: Country,
        coll_open: CollOpen,
        coll: Coll,
        date_open: DateOpen,
        date_format: DateFormat,
        date_close: DateClose,
    }

    pub fn icu() -> Option<&'static Icu> {
        static ICU: OnceLock<Option<Icu>> = OnceLock::new();
        ICU.get_or_init(|| {
            // SAFETY: biblioteka systemowa zostaje załadowana do końca procesu, a typy wskaźników
            // odpowiadają deklaracjom z unicode/uloc.h i ucol.h i udat.h (stabilne C API ICU)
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
                    date_open: std::mem::transmute::<unsafe extern "system" fn() -> isize, DateOpen>(
                        GetProcAddress(lib, s!("udat_open"))?,
                    ),
                    date_format: std::mem::transmute::<unsafe extern "system" fn() -> isize, DateFormat>(
                        GetProcAddress(lib, s!("udat_format"))?,
                    ),
                    date_close: std::mem::transmute::<unsafe extern "system" fn() -> isize, DateClose>(
                        GetProcAddress(lib, s!("udat_close"))?,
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

        pub fn date(&self, ms: i64, lang: &str) -> Option<String> {
            const NONE: i32 = -1;
            const MEDIUM: i32 = 2;
            let lang = CString::new(lang).ok()?;
            let (mut status, mut buf) = (0, [0u16; 64]);
            // SAFETY: język kończy się zerem, puste wskaźniki to strefa systemu i brak wzorca,
            // a formater jest zamykany zaraz po użyciu
            let n = unsafe {
                let null = std::ptr::null();
                let f = (self.date_open)(NONE, MEDIUM, lang.as_ptr(), null, -1, null, 0, &mut status);
                if f.is_null() || status > 0 {
                    return None;
                }
                let none = std::ptr::null_mut();
                let n = (self.date_format)(f, ms as f64, buf.as_mut_ptr(), buf.len() as i32, none, &mut status);
                (self.date_close)(f);
                n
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
    }
}

/// Liczba całkowita z odstępami tysięcy; polski, hiszpański i włoski dzielą dopiero od pięciu cyfr.
pub fn grouped(n: u64, lang: &str) -> String {
    let (sep, from) = match lang.split('-').next().unwrap_or("") {
        "pl" | "hu" => ('\u{a0}', 5),
        "ru" | "uk" | "cs" | "sv" | "nb" | "fi" => ('\u{a0}', 4),
        "es" | "it" => ('.', 5),
        "fr" => ('\u{202f}', 4),
        "de" | "pt" | "nl" | "tr" | "id" | "vi" | "ro" | "el" | "da" => ('.', 4),
        _ => (',', 4),
    };
    let digits = n.to_string();
    if digits.len() < from {
        return digits;
    }
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(d);
    }
    out
}

/// Wiersz języka z regions-table.txt: pierwsza grupa to kraje, druga daty; nieznany język dostaje angielski.
#[cfg(any(not(windows), test))]
fn table(lang: &str, dates: bool) -> impl Iterator<Item = &'static str> {
    let rows = |l: &str| {
        let mut all = include_str!("regions-table.txt").lines().filter(|r| r.split('\t').next() == Some(l));
        all.nth(usize::from(dates))
    };
    rows(lang).or_else(|| rows("en")).unwrap_or("").split('\t').skip(1)
}

#[cfg(any(not(windows), test))]
fn table_country(code: &str, lang: &str) -> Option<String> {
    let mut all = table(lang, false);
    all.find_map(|c| c.strip_prefix(code)).map(str::to_string)
}

#[cfg(any(not(windows), test))]
fn table_date(ms: i64, lang: &str) -> Option<String> {
    let (y, m, d) = crate::history::civil(ms);
    let text = table(lang, true).nth(m as usize - 1)?.replace("{d}", &d.to_string()).replace("{0}", &format!("{d:02}"));
    Some(text.replace("{y}", &y.to_string()).replace("{b}", &(y + 543).to_string()))
}

/// Intl.DisplayNames(lang, { type: 'region' }); bez nazwy zostaje sam kod kraju.
pub fn country(code: &str, lang: &str) -> String {
    #[cfg(windows)]
    if let Some(name) = sys::icu().and_then(|i| i.country(code, &locale(lang))) {
        return name;
    }
    #[cfg(not(windows))]
    if let Some(name) = table_country(code, lang) {
        return name;
    }
    let _ = lang;
    code.to_string()
}

/// Intl.DateTimeFormat(lang, { dateStyle: 'medium' }) w strefie systemu; None bez ICU.
pub fn date(ms: i64, lang: &str) -> Option<String> {
    #[cfg(windows)]
    return sys::icu()?.date(ms, &locale(lang));
    #[cfg(not(windows))]
    table_date(ms, lang)
}

/// Pary (kod, nazwa) w kolejności localeCompare języka; bez ICU jak listy utworów.
pub fn sort(lang: &str, names: &mut [(String, String)]) {
    #[cfg(windows)]
    if sys::icu().is_some_and(|i| i.sort(&locale(lang), names)) {
        return;
    }
    let _ = lang;
    names.sort_by_cached_key(|n| crate::collate::key(&n.1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_like_to_locale_string() {
        let all = |n: u64| ["en", "pl", "de", "es", "fr", "pt-BR", "it"].map(|l| grouped(n, l));
        assert_eq!(all(999), ["999"; 7]);
        assert_eq!(all(1234), ["1,234", "1234", "1.234", "1234", "1\u{202f}234", "1.234", "1234"]);
        assert_eq!(grouped(1_234_567, "pl"), "1\u{a0}234\u{a0}567");
        assert_eq!(grouped(12_345, "it"), "12.345");
        assert_eq!(["ru", "uk", "cs", "sv", "nb", "fi"].map(|l| grouped(1234, l)), ["1\u{a0}234"; 6]);
        assert_eq!(["hu", "ro", "el", "da"].map(|l| grouped(1234, l)), ["1234", "1.234", "1.234", "1.234"]);
        assert_eq!(["nl", "tr", "id", "vi"].map(|l| grouped(1234, l)), ["1.234"; 4]);
    }

    #[test]
    fn table_has_the_names_and_dates_of_icu() {
        assert_eq!(table_country("PL", "en").as_deref(), Some("Poland"));
        assert_eq!(table_country("DE", "pl").as_deref(), Some("Niemcy"));
        assert_eq!(table_country("XX", "pl"), None);
        let noon = 1_700_049_600_000;
        let day = |ms, lang| table_date(ms, lang).unwrap();
        assert_eq!(day(noon, "en"), "Nov 15, 2023");
        assert_eq!(day(noon, "pl"), "15 lis 2023");
        assert_eq!(day(noon, "th"), "15 พ.ย. 2566");
        assert_eq!(day(1_709_208_000_000, "de"), "29.02.2024");
        assert_eq!(day(1_704_369_600_000, "ja"), "2024/01/04");
    }

    #[test]
    fn icu_names_match_intl() {
        // icu.dll jest w Windows 10 1703+, a inne systemy oddają kod
        if cfg!(windows) {
            assert_eq!(country("PL", "en"), "Poland");
            assert_eq!(country("DE", "pl"), "Niemcy");
            // południe UTC to ten sam dzień w każdej strefie od -12 do +11
            assert_eq!(date(1_700_049_600_000, "en").as_deref(), Some("Nov 15, 2023"));
            assert_eq!(date(1_700_049_600_000, "pl").as_deref(), Some("15 lis 2023"));
            let mut v = vec![
                ("AT".to_string(), "Österreich".to_string()),
                ("PL".to_string(), "Polen".to_string()),
                ("NO".to_string(), "Norwegen".to_string()),
            ];
            sort("de", &mut v);
            assert_eq!(v[0].0, "NO");
        }
    }
}
